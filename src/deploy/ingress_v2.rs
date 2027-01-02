//! External publication through the authenticated, observed ArtifactAgent.
use super::*;
use crate::api::AdmissionClock;
use anyhow::ensure;
use nrz_contract::application_package_v1::APPLICATION_EROFS_PROFILE_V1;
use nrz_contract::source_bundle_v2::FileEntry;
use nrz_source_publisher::ingress_v2::{
    FrozenTreeBlob, OpenNotSent, PreOpenDiagnostic, PreOpenStage, PublicationOutcome,
    TransferProvider, TransferTarget,
};
use std::io::Write as _;
use std::net::SocketAddr;

pub(super) fn validate_configuration() -> anyhow::Result<()> {
    let transfer = std::env::var_os("NRZ_SOURCE_TRANSFER");
    let profile = std::env::var_os("NRZ_SOURCE_PACKAGE_PROFILE");
    validate_values(transfer.as_deref(), profile.as_deref())
}

fn validate_values(
    transfer: Option<&std::ffi::OsStr>,
    profile: Option<&std::ffi::OsStr>,
) -> anyhow::Result<()> {
    if transfer.is_some_and(|value| value == "V1") {
        return Err(output::coded_error(
            "CLI_UPDATE_REQUIRED",
            "Source V1 deployment writes are no longer supported; remove NRZ_SOURCE_TRANSFER=V1",
        ));
    }
    if transfer.is_some_and(|value| value != "V2") {
        return Err(output::coded_error(
            "INVALID_ARGUMENT",
            "NRZ_SOURCE_TRANSFER must be V2",
        ));
    }
    if profile.is_some_and(|value| value != APPLICATION_EROFS_PROFILE_V1) {
        return Err(output::coded_error(
            "INVALID_ARGUMENT",
            format!("NRZ_SOURCE_PACKAGE_PROFILE must be {APPLICATION_EROFS_PROFILE_V1}"),
        ));
    }
    Ok(())
}

pub(super) struct PublicationScope<'a> {
    pub deployment_id: &'a str,
    pub workspace_id: &'a str,
    pub project_id: &'a str,
    pub environment_id: &'a str,
    pub attempt: u32,
}

pub(super) async fn publish(
    client: &ApiClient,
    plan: &plan::DeployPlan,
    scope: PublicationScope<'_>,
    source_admitted_or_unknown: &mut bool,
    json: bool,
    build_logs: Option<&BuildLogEmitter>,
) -> anyhow::Result<()> {
    let PublicationScope {
        deployment_id,
        workspace_id,
        project_id,
        environment_id,
        attempt,
    } = scope;
    let (verified, mut provider) = timed_stage("packaging", json, build_logs, async {
        let frozen = tempfile::Builder::new()
            .prefix("nrz-source-v2-")
            .tempdir()?;
        let tree = frozen.path().join("tree");
        let (bytes, verified) = plan.freeze_source_bundle(
            crate::artifact::source_bundle_v1::RuntimeDependencyPackaging::Embedded,
            &tree,
        )?;
        {
            let mut manifest = std::fs::File::create(frozen.path().join("manifest"))?;
            manifest.write_all(&bytes)?;
            manifest.sync_all()?;
        }
        let mut blobs = vec![FrozenTreeBlob {
            hash: digest(verified.manifest_blake3())?,
            bytes: verified.manifest_size_bytes(),
            path: "manifest".into(),
        }];
        for entry in &verified.wire().files {
            if let FileEntry::File {
                path,
                blob_digest,
                size,
                ..
            } = entry
            {
                blobs.push(FrozenTreeBlob {
                    hash: digest(&blob_digest.value)?,
                    bytes: *size,
                    path: Path::new("tree").join(&path.0),
                });
            }
        }
        let provider = TransferProvider::bind_frozen_tree(frozen, blobs)
            .await
            .map_err(|error| match error.downcast_ref::<PreOpenDiagnostic>() {
                Some(diagnostic) => pre_open_cli_error(diagnostic),
                None => error,
            })?;
        Ok((verified, provider))
    })
    .await?;
    let summary = verified.summary();
    let operation_id = Uuid::now_v7();
    let idempotency_key = Uuid::now_v7();
    let body: nrz_api::AdmitRequestBody = serde_json::from_value(serde_json::json!({
        "deploymentId":deployment_id,
        "operationId":operation_id,
        "cliIdempotencyKey":idempotency_key,
        "cliAttemptId":Uuid::now_v7(),
        "protocolVersion":2,
        "packageProfile":APPLICATION_EROFS_PROFILE_V1,
        "manifest":{"algorithm":"BLAKE3","value":verified.manifest_blake3()},
        "manifestSizeBytes":verified.manifest_size_bytes(),
        "fileCount":summary.file_count,
        "logicalStaticBytes":summary.logical_static_bytes,
        "artifactBytes":summary.artifact_size_bytes,
        "maxFileSize":summary.max_static_file_size_bytes,
        "cliEndpointId":provider.endpoint_id(),
    }))?;
    // Retries are confined to this exact frozen input and live endpoint identity.
    let (admitted, clock) = timed_stage("admission", json, build_logs, async {
        let (admitted, clock) = admit(client, deployment_id, &body, source_admitted_or_unknown)
            .await
            .map_err(|error| map_publication_error(error, json, &plan.artifact.file_breakdown))?;
        validate_admission(
            &admitted,
            &body,
            workspace_id,
            project_id,
            environment_id,
            attempt,
        )?;
        if admitted.state == nrz_api::Admit200ResponseState::Closed {
            require_published(&admitted)?;
        }
        Ok((admitted, clock))
    })
    .await?;
    if admitted.state == nrz_api::Admit200ResponseState::Closed {
        const CONFIRMED: &str = "Source V2 publication confirmed by authenticated admission";
        output::status(json, "~", CONFIRMED, output::Phase::Deploy);
        if let Some(emitter) = build_logs {
            emitter.info(BuildLogPhase::Upload, CONFIRMED);
        }
        return Ok(());
    }
    let reporter = client;
    let client = client.clone();
    let receiver = admitted.clone();
    // The pull protocol has no all-bytes-sent boundary before exact publication.
    timed_stage("transfer_and_publication", json, build_logs, async {
        let PreparedTransfer {
            grant,
            addresses,
            opening_deadline,
            deadline,
        } = match prepare_admitted_transfer(&admitted, clock, source_admitted_or_unknown) {
            Ok(transfer) => transfer,
            Err(diagnostic) => {
                let report = parameter_failure(&diagnostic, admitted.receiver_relay_url.is_some());
                send_transport_report(
                    reporter,
                    deployment_id,
                    operation_id,
                    idempotency_key,
                    report,
                )
                .await;
                return Err(transfer_parameter_error(&diagnostic, clock));
            }
        };
        let observation = provider.observe_transport(
            admitted.receiver_relay_url.as_deref(),
            format!(
                "{}.{}.{}",
                operation_id, admitted.receiver_session_id, admitted.input_digest
            ),
        );
        let frozen = body.clone();
        let pending_vote = std::sync::Arc::new(tokio::sync::Mutex::new(None));
        let during_transfer = pending_vote.clone();
        let transfer = provider
            .publish_resume_with_reconciliation(
                TransferTarget {
                    endpoint_id: admitted.receiver_endpoint_id.clone(),
                    direct_addresses: addresses,
                    operation_id,
                    session_id: admitted.receiver_session_id,
                    manifest_blake3: verified.manifest_blake3().into(),
                },
                grant.to_owned(),
                opening_deadline,
                deadline,
                move || {
                    let (client, body, receiver) = (client.clone(), body.clone(), receiver.clone());
                    let vote = during_transfer.clone();
                    async move {
                        let mut pending = vote.lock().await;
                        reconcile_before(&client, &body, &receiver, deadline, &mut pending).await
                    }
                },
            );
        tokio::pin!(transfer);
        let result=loop {
            tokio::select!{
                result=&mut transfer => break result,
                _=tokio::time::sleep(std::time::Duration::from_secs(2)), if !json => {
                    if let Some((attempt,path,bytes))=observation.progress(){
                        eprintln!("  Upload · attempt {attempt} · {path} · {bytes} encoded bytes sent");
                    }
                }
            }
        };
        if let Some(report) = observation.report() {
            if !json {
                let path=report["acceptedPath"].as_str().unwrap_or("unknown");
                let attempts=report["attempts"].as_u64().unwrap_or_default();
                let outcome=report["result"].as_str().unwrap_or("unknown");
                eprintln!("  Source {outcome} · accepted via {path} · attempts {attempts} · ID {operation_id}");
            }
            send_transport_report(
                reporter,
                deployment_id,
                operation_id,
                idempotency_key,
                report,
            )
            .await;
        }
        let mut pending = pending_vote.lock().await;
        let result = observe_final(result, reporter, &frozen, &admitted, &mut pending).await;
        complete_transfer(result, operation_id, source_admitted_or_unknown)
    })
    .await
}

fn parameter_failure(diagnostic: &PreOpenDiagnostic, offered: bool) -> serde_json::Value {
    let details = serde_json::json!(diagnostic);
    let first = &details["failures"][0];
    serde_json::json!({
        "attempts":0, "proxy":false, "resumed":false, "socketRebound":false,
        "relayOffered":offered, "relayState":if offered {"unattempted"} else {"absent"},
        "firstPath":"unknown", "lastPath":"unknown","acceptedPath":"unknown","firstRequestPath":"unknown", "connectedMs":null,
        "firstAcceptedAttempt":null, "acceptedMs":null, "firstRequestMs":null,
        "elapsedMs":first["elapsedMs"], "result":"failed", "stage":first["stage"],
        "reason":first["reason"], "failures":details["failures"]
    })
}

async fn send_transport_report(
    reporter: &ApiClient,
    deployment_id: &str,
    operation_id: Uuid,
    idempotency_key: Uuid,
    mut report: serde_json::Value,
) {
    report["operationId"] = operation_id.to_string().into();
    report["deploymentId"] = deployment_id.into();
    report["cliIdempotencyKey"] = idempotency_key.to_string().into();
    let _ = tokio::time::timeout(
        std::time::Duration::from_millis(750),
        reporter.report_source_transport(report),
    )
    .await;
}

struct PreparedTransfer<'a> {
    grant: &'a str,
    addresses: Vec<SocketAddr>,
    opening_deadline: tokio::time::Instant,
    deadline: tokio::time::Instant,
}

/// Prepare the opening parameters of an exact, validated ACTIVE admission.
fn prepare_admitted_transfer<'a>(
    admitted: &'a nrz_api::Admit200Response,
    clock: AdmissionClock,
    source_admitted_or_unknown: &mut bool,
) -> Result<PreparedTransfer<'a>, Box<PreOpenDiagnostic>> {
    let started = tokio::time::Instant::now();
    let failure = |reason| {
        Box::new(PreOpenDiagnostic::before_connect(
            Some(admitted.operation_id),
            PreOpenStage::TransferParameters,
            reason,
            started.elapsed(),
        ))
    };
    (|| {
        let grant = admitted
            .transfer_grant
            .as_deref()
            .ok_or_else(|| failure("grant_unavailable"))?;
        if grant.is_empty() || grant.len() > 8192 {
            return Err(failure("invalid_grant"));
        }
        let addresses = admitted
            .receiver_direct_addresses
            .as_ref()
            .ok_or_else(|| failure("addresses_unavailable"))?
            .iter()
            .map(|address| address.parse())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| failure("invalid_address"))?;
        // Date has one-second resolution. Charge that rounding interval and
        // the full request round trip. A slow reply or a replay cannot reset
        // either budget, and wall-clock changes on the client have no effect.
        let upper = clock
            .date
            .and_then(|date| date.checked_add_signed(chrono::TimeDelta::seconds(1)))
            .ok_or_else(|| failure("invalid_grant"))?
            .max(admitted.observed_at);
        let deadline = |expiry: chrono::DateTime<chrono::Utc>, reason| {
            (expiry - upper)
                .to_std()
                .ok()
                .and_then(|remaining| clock.sent_at.checked_add(remaining))
                .filter(|until| *until > started)
                .ok_or_else(|| failure(reason))
        };
        Ok(PreparedTransfer {
            grant,
            addresses,
            opening_deadline: deadline(
                admitted.expires_at.min(admitted.observation_valid_until),
                "admission_expired",
            )?,
            deadline: deadline(admitted.expires_at, "operation_expired")?,
        })
    })()
    .inspect_err(|_| {
        // The provider has not been started for this grant.
        *source_admitted_or_unknown = false;
    })
}

// Both the provider and the inner read can time out first. Retain only
// the pending vote for the final observation, never an in-flight write.
// No task runs after the provider or the final observation retires.
type SourceVote = Option<futures::future::BoxFuture<'static, anyhow::Result<ApiClient>>>;

// A deadline can expire while the receiver's final reply is in flight.
// Read back the original operation once the provider is retired. The
// transfer deadline and the receiver's authority are never extended.
async fn observe_final(
    result: anyhow::Result<PublicationOutcome>,
    client: &ApiClient,
    body: &nrz_api::AdmitRequestBody,
    original: &nrz_api::Admit200Response,
    pending: &mut SourceVote,
) -> anyhow::Result<PublicationOutcome> {
    // The provider timeout polls its inner reconciliation first. At the
    // shared deadline either timer can win, with the same unknown outcome.
    if matches!(result, Ok(PublicationOutcome::Reconcile))
        || result
            .as_ref()
            .is_err_and(|error| error.is::<AdmissionDeadline>())
    {
        return reconcile_before(
            client,
            body,
            original,
            tokio::time::Instant::now() + Duration::from_secs(10),
            pending,
        )
        .await;
    }
    result
}

fn complete_transfer(
    result: anyhow::Result<PublicationOutcome>,
    operation_id: Uuid,
    source_admitted_or_unknown: &mut bool,
) -> anyhow::Result<()> {
    if let Err(error) = &result
        && let Some(proof) = error.downcast_ref::<OpenNotSent>()
        && proof.operation_id() == operation_id
    {
        // The owner acknowledged this grant, but our retired endpoint never presented it.
        *source_admitted_or_unknown = false;
        return Err(pre_open_cli_error(proof.diagnostic()));
    }
    ensure!(
        result? == PublicationOutcome::Published,
        "Source V2 publication deadline; original operation may remain pending"
    );
    Ok(())
}

fn transfer_parameter_error(
    diagnostic: &PreOpenDiagnostic,
    clock: AdmissionClock,
) -> anyhow::Error {
    if clock.date.is_none() {
        return crate::errors::CliError::new("INTERNAL_ERROR",
            "Cannot verify the source publication deadline. The API response has a missing or invalid HTTP Date header.")
            .phase(output::Phase::Deploy)
            .details(serde_json::json!({"sourcePublication": {"preOpen": diagnostic}}))
            .into_anyhow();
    }
    pre_open_cli_error(diagnostic)
}

fn pre_open_cli_error(diagnostic: &PreOpenDiagnostic) -> anyhow::Error {
    let handshake_timeout = diagnostic.quic_handshake_timed_out();
    let code = if handshake_timeout {
        "UPLOAD_FAILED"
    } else {
        "INTERNAL_ERROR"
    };
    let error = crate::errors::CliError::new(code, diagnostic.to_string())
        .phase(output::Phase::Deploy)
        .details(serde_json::json!({"sourcePublication": {"preOpen": diagnostic}}));
    if handshake_timeout {
        return error
            .hint("Check outbound UDP and WebSocket access over TCP/443 where relay is available, or retry from another network. Share the source operation ID and pre-Open diagnostic with support if the timeout recurs.")
            .into_anyhow();
    }
    error.into_anyhow()
}

async fn timed_stage<T>(
    stage: &'static str,
    json: bool,
    build_logs: Option<&BuildLogEmitter>,
    work: impl std::future::Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    let started = tokio::time::Instant::now();
    emit_stage(stage, "started", 0, json, build_logs);
    let result = work.await;
    emit_stage(
        stage,
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
        started.elapsed().as_millis(),
        json,
        build_logs,
    );
    result
}

fn emit_stage(
    stage: &str,
    event: &str,
    elapsed_ms: u128,
    json: bool,
    build_logs: Option<&BuildLogEmitter>,
) {
    let message = format!("Source V2 {stage} {event} ({elapsed_ms} ms)");
    if json {
        output::log_info_structured(
            "deploy",
            &message,
            &serde_json::json!({
                "sourcePublication": {"stage": stage, "event": event, "elapsedMs": elapsed_ms}
            }),
        );
    } else {
        output::status(false, "~", &message, output::Phase::Deploy);
    }
    if let Some(emitter) = build_logs {
        emitter.info(BuildLogPhase::Upload, &message);
    }
}

async fn reconcile_before(
    client: &ApiClient,
    body: &nrz_api::AdmitRequestBody,
    original: &nrz_api::Admit200Response,
    deadline: tokio::time::Instant,
    pending: &mut SourceVote,
) -> anyhow::Result<PublicationOutcome> {
    let mut source_admitted_or_unknown = true;
    let (result, _) = admit_before(
        // The transfer and the read-only final observation each have a
        // monotonic deadline. Neither can renew the source grant.
        &client.after_approval()?.with_build_deadline(None),
        &body.deployment_id.to_string(),
        body,
        &mut source_admitted_or_unknown,
        Some(deadline),
        pending,
    )
    .await?;
    ensure!(
        result.operation_id == original.operation_id
            && result.cli_idempotency_key == original.cli_idempotency_key
            && result.input == original.input,
        "authenticated reconciliation changed the exact source operation or scope"
    );
    validate_receiver_custody(&result, original)?;
    if result.state == nrz_api::Admit200ResponseState::Active {
        return Ok(PublicationOutcome::Reconcile);
    }
    require_published(&result)?;
    Ok(PublicationOutcome::Published)
}

async fn admit(
    client: &ApiClient,
    deployment: &str,
    body: &nrz_api::AdmitRequestBody,
    source_admitted_or_unknown: &mut bool,
) -> anyhow::Result<(nrz_api::Admit200Response, AdmissionClock)> {
    admit_before(
        client,
        deployment,
        body,
        source_admitted_or_unknown,
        None,
        &mut None,
    )
    .await
}

#[derive(Debug)]
struct AdmissionDeadline;

impl std::fmt::Display for AdmissionDeadline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Source V2 admission deadline; original operation may remain pending")
    }
}

impl std::error::Error for AdmissionDeadline {}

async fn admit_before(
    client: &ApiClient,
    deployment: &str,
    body: &nrz_api::AdmitRequestBody,
    source_admitted_or_unknown: &mut bool,
    transfer_deadline: Option<tokio::time::Instant>,
    pending: &mut SourceVote,
) -> anyhow::Result<(nrz_api::Admit200Response, AdmissionClock)> {
    let mut attempts = client.polling()?;
    let mut client = attempts();
    let mut deadline = transfer_deadline
        .unwrap_or_else(|| tokio::time::Instant::now() + SOURCE_REGISTRATION_RETRY_BUDGET);
    let mut delay = SOURCE_REGISTRATION_INITIAL_RETRY_DELAY;
    loop {
        let mut now = tokio::time::Instant::now();
        ensure!(now < deadline, AdmissionDeadline);
        if let Some(wait) = pending.as_mut() {
            let approved = tokio::time::timeout_at(deadline, wait)
                .await
                .map_err(|_| AdmissionDeadline)??;
            // A ready vote and its timer can win the same poll. Keep an
            // unused decision for the final read if we cannot send it now.
            now = tokio::time::Instant::now();
            if now >= deadline {
                *pending = Some(Box::pin(std::future::ready(Ok(approved))));
                return Err(AdmissionDeadline.into());
            }
            client = approved;
            *pending = None;
        }
        // Only a first owner quota refusal proves no admission. An earlier
        // unavailable reply may hide committed custody, even if a retry refuses.
        let previous_outcome_unknown = *source_admitted_or_unknown;
        *source_admitted_or_unknown = true;
        let request_deadline = deadline.min(now + SOURCE_REGISTRATION_REQUEST_TIMEOUT);
        let result = tokio::time::timeout_at(
            request_deadline,
            client.admit_static_source_v2(deployment, body.clone()),
        )
        .await;
        let pause = match result {
            Ok(Err(error)) if crate::errors::pending_approval(&error).is_some() => {
                // The gate refused this attempt before mutation. Keep
                // custody unknown if an earlier reply was lost.
                *source_admitted_or_unknown = previous_outcome_unknown;
                if transfer_deadline.is_some() {
                    let voter = client.clone();
                    *pending = Some(Box::pin(async move {
                        voter.approved_retry(&error).await?.ok_or(error)
                    }));
                } else {
                    let waiting = tokio::time::Instant::now();
                    client = client.approved_retry(&error).await?.ok_or(error)?;
                    deadline += waiting.elapsed();
                }
                continue;
            }
            Ok(_) if tokio::time::Instant::now() >= request_deadline => delay,
            Ok(Ok(response)) => return Ok(response),
            Ok(Err(error)) => {
                let Some(retry) = classify_api_retry(&error) else {
                    if !previous_outcome_unknown
                        && error
                            .downcast_ref::<crate::api::StructuredApiError>()
                            .is_some_and(|error| {
                                error.status == reqwest::StatusCode::FORBIDDEN
                                    && error.code == "LIMIT_EXCEEDED"
                            })
                    {
                        *source_admitted_or_unknown = false;
                    }
                    return Err(error);
                };
                retry.retry_after.unwrap_or(delay)
            }
            Err(_) => delay,
        };
        let now = tokio::time::Instant::now();
        if now < deadline {
            tokio::time::sleep_until(now + pause.min(deadline - now)).await;
        }
        client = attempts();
        delay = delay
            .saturating_mul(2)
            .min(SOURCE_REGISTRATION_MAX_RETRY_DELAY);
    }
}

fn validate_admission(
    result: &nrz_api::Admit200Response,
    body: &nrz_api::AdmitRequestBody,
    workspace: &str,
    project: &str,
    environment: &str,
    attempt: u32,
) -> anyhow::Result<()> {
    let mut expected = serde_json::to_value(body)?;
    let object = expected
        .as_object_mut()
        .context("admission body must be an object")?;
    object.remove("operationId");
    object.remove("cliIdempotencyKey");
    object.insert(
        "workspaceId".into(),
        serde_json::to_value(Uuid::parse_str(workspace)?)?,
    );
    object.insert(
        "projectId".into(),
        serde_json::to_value(Uuid::parse_str(project)?)?,
    );
    object.insert(
        "environmentId".into(),
        serde_json::to_value(Uuid::parse_str(environment)?)?,
    );
    // Deployment source registration uses retry_count; publication uses its
    // positive attempt identity, exactly as the authenticated admission owner.
    let publication_attempt = attempt
        .checked_add(1)
        .context("deployment attempt overflow")?;
    object.insert(
        "deploymentAttempt".into(),
        serde_json::json!(publication_attempt),
    );
    ensure!(
        result.operation_id == body.operation_id
            && result.cli_idempotency_key == body.cli_idempotency_key
            && serde_json::to_value(&result.input)? == expected,
        "authenticated admission changed the exact source operation or scope"
    );
    ensure!(
        !result.receiver_session_id.is_nil() && !result.receiver_instance_id.is_nil(),
        "admission lacks receiver custody identity"
    );
    Ok(())
}

fn validate_receiver_custody(
    result: &nrz_api::Admit200Response,
    original: &nrz_api::Admit200Response,
) -> anyhow::Result<()> {
    ensure!(
        result.receiver_session_id == original.receiver_session_id
            && result.receiver_instance_id == original.receiver_instance_id
            && result.receiver_endpoint_id == original.receiver_endpoint_id,
        "authenticated reconciliation changed the original receiver custody"
    );
    Ok(())
}

fn require_published(result: &nrz_api::Admit200Response) -> anyhow::Result<()> {
    if result.state != nrz_api::Admit200ResponseState::Closed {
        anyhow::bail!("Source V2 publication unresolved; original operation may remain pending");
    }
    const DENIED: &str = "COMPUTE_EXPOSURE_CHANGE_REQUIRES_AUTHORIZATION";
    let (code, message, hint) = match result.terminal_reason.as_deref() {
        Some("PUBLISHED") => return Ok(()),
        Some("PACKAGING_FAILED") => (
            "ARTIFACT_PACKAGING_FAILED",
            "ONREZA could not package the uploaded artifact",
            "Check the build output. If it includes native dependencies, build them for the deployment runtime's OS, architecture, and ABI before redeploying.",
        ),
        Some(DENIED) => (
            DENIED,
            "Public access requires explicit authorization",
            "Keep the endpoint private or authorize public access before deploying.",
        ),
        Some("EXPIRED") => (
            "ARTIFACT_PUBLICATION_EXPIRED",
            "Source publication expired",
            "Start a new deployment to upload the source again.",
        ),
        _ => (
            "ARTIFACT_PUBLICATION_CLOSED",
            "Source publication closed without publishing",
            "Check the deployment status and the source publication details.",
        ),
    };
    Err(crate::errors::CliError::new(
        code,
        format!(
            "{message} for deployment {} (source operation {}).",
            result.input.deployment_id, result.operation_id
        ),
    )
    .phase(output::Phase::Deploy)
    .hint(hint)
    .details(serde_json::json!({
        "deploymentId": result.input.deployment_id,
        "sourcePublication": {
            "operationId": result.operation_id,
            "terminalReason": result.terminal_reason,
        },
    }))
    .into_anyhow())
}

fn digest(input: &str) -> anyhow::Result<[u8; 32]> {
    ensure!(input.len() == 64, "invalid BLAKE3 digest");
    let mut digest = [0u8; 32];
    for (output, pair) in digest.iter_mut().zip(input.as_bytes().as_chunks::<2>().0) {
        let pair = std::str::from_utf8(pair)?;
        *output = u8::from_str_radix(pair, 16)?;
    }
    Ok(digest)
}

#[cfg(test)]
#[path = "ingress_v2_tests.rs"]
mod tests;
