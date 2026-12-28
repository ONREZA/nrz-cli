use anyhow::Context;
use base64::{Engine, prelude::BASE64_STANDARD};
use nrz_api::*;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    api::{ApiClient, StructuredApiError},
    auth, output,
};

use super::kv_v2::{
    AttachmentsCommand, BranchesCommand, DataCommand, KvV2Args, KvV2Command, StoresCommand,
};

const OUTCOME_UNKNOWN_MESSAGE: &str = "KV write outcome is unknown. The request may have taken effect; it was not replayed. Inspect the branch before deciding whether to retry.";

pub async fn run(
    args: KvV2Args,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
) -> anyhow::Result<()> {
    let client = auth::connect_workspace(token, workspace, json).await?;
    let value = match args.command {
        KvV2Command::Regions { store } => serde_json::to_value(client.kv2_regions(store).await?)?,
        KvV2Command::Stores { command } => stores(&client, command, json).await?,
        KvV2Command::Branches { store, command } => {
            branches(
                &client,
                store.context("--store is required")?,
                command,
                json,
            )
            .await?
        }
        KvV2Command::Attachments { command } => attachments(&client, command, json).await?,
        KvV2Command::Data {
            store,
            branch,
            command,
        } => {
            let body = data_request(command)?;
            let mutation = matches!(
                body,
                RequestRequestBody::Object2(_)
                    | RequestRequestBody::Object3(_)
                    | RequestRequestBody::Operation(_)
            );
            // Mutations are sent once: an unknown outcome must never trigger automatic replay.
            let result = client
                .kv2_request(
                    store.context("--store is required")?,
                    branch.context("--branch is required")?,
                    body,
                )
                .await
                .map_err(|error| {
                    let refused = error
                        .downcast_ref::<StructuredApiError>()
                        .is_some_and(|error| {
                            error.status.is_client_error()
                                && error.status != reqwest::StatusCode::REQUEST_TIMEOUT
                                && !error.code.starts_with("HTTP_")
                        });
                    if mutation && !refused {
                        output::coded_error("OUTCOME_UNKNOWN", OUTCOME_UNKNOWN_MESSAGE)
                    } else {
                        error
                    }
                })?;
            if let Request200Response2::Object5(error) = &result {
                let message = if error.code == Request200Response2Object5Code::OutcomeUnknown {
                    OUTCOME_UNKNOWN_MESSAGE
                } else {
                    "KV operation failed; the request was not replayed."
                };
                return Err(output::coded_error(error.code.to_string(), message));
            }
            serde_json::to_value(result)?
        }
    };
    if json {
        output::json_output(&value);
    } else {
        eprintln!(
            "{}",
            output::terminal_text(&serde_json::to_string_pretty(&value)?)
        );
    }
    Ok(())
}

async fn attachments(
    client: &ApiClient,
    command: AttachmentsCommand,
    json: bool,
) -> anyhow::Result<Value> {
    Ok(match command {
        AttachmentsCommand::Get(target) => serde_json::to_value(
            client
                .kv2_attachment(target.project_id, target.environment_id)
                .await?,
        )?,
        AttachmentsCommand::Set {
            mutation,
            store,
            branch,
        } => serde_json::to_value(
            client
                .kv2_set_attachment(
                    mutation.target.project_id,
                    AttachmentRequestBody {
                        environment_id: mutation.target.environment_id,
                        store_id: store,
                        branch_id: branch,
                        expected_generation: mutation.expected_generation,
                        ..Default::default()
                    },
                )
                .await?,
        )?,
        AttachmentsCommand::Delete { mutation, force } => {
            let target = mutation.target;
            super::remote::confirm_deletion(
                "KV attachment environment",
                &target.environment_id.to_string(),
                force,
                json,
            )?;
            serde_json::to_value(
                client
                    .kv2_delete_attachment(
                        target.project_id,
                        target.environment_id,
                        mutation.expected_generation,
                    )
                    .await?,
            )?
        }
    })
}

// Resume a protected create with exactly the identities that were reviewed.
fn creation_error(error: anyhow::Error, id: Uuid, main: Option<Uuid>) -> anyhow::Error {
    let Some(mut approval) = crate::errors::approval_required(&error) else {
        return error;
    };
    let details = approval
        .details
        .get_or_insert_with(|| serde_json::json!({}));
    details["id"] = id.to_string().into();
    approval.message.push_str(&format!(" Keep --id {id}"));
    if let Some(branch) = main {
        details["mainBranchId"] = branch.to_string().into();
        approval
            .message
            .push_str(&format!(" --main-branch-id {branch}"));
    }
    approval.message.push('.');
    approval.into_anyhow()
}

async fn stores(client: &ApiClient, command: StoresCommand, json: bool) -> anyhow::Result<Value> {
    Ok(match command {
        StoresCommand::List(page) => {
            let mut result = client.kv2_stores(page.after, page.limit).await?;
            for store in &mut result.stores {
                prefer_store_display_name(store, json);
            }
            serde_json::to_value(result)?
        }
        StoresCommand::Create {
            configuration,
            main_branch_id,
        } => {
            let (client, seed) =
                client.creation_attempt(configuration.id.is_none() || main_branch_id.is_none())?;
            let id = configuration.id.unwrap_or_else(|| seed.id("kv-store"));
            let main_branch_id = main_branch_id.unwrap_or_else(|| seed.id("kv-main"));
            let mut result = client.kv2_create_store(StoreRequestBody {
                id,
                main_branch_id,
                name: configuration.name,
                region: configuration.region,
                batch_window_ms: configuration.batch_window_ms,
            }).await.map_err(|error|creation_error(error,id,Some(main_branch_id))).with_context(|| format!("store creation request id={id} main-branch-id={main_branch_id}; no automatic retry; reuse both IDs with the identical request if retrying"))?;
            anyhow::ensure!(
                result.store.id == id
                    && result.store.main_branch_id == Some(main_branch_id)
                    && result.branch.id == main_branch_id
                    && result.branch.store_id == id,
                "platform returned different Store or branch IDs for store request id={id} main-branch-id={main_branch_id}"
            );
            prefer_store_display_name(&mut result.store, json);
            serde_json::to_value(result)?
        }
        StoresCommand::Info { id } => {
            let mut store = client.kv2_store(id).await?;
            prefer_store_display_name(&mut store, json);
            serde_json::to_value(store)?
        }
        StoresCommand::Delete { id, force } => {
            super::remote::confirm_deletion("store", &id.to_string(), force, json)?;
            serde_json::to_value(client.kv2_delete_store(id).await?)?
        }
    })
}

fn prefer_store_display_name(store: &mut Store200ResponseStore, json: bool) {
    if !json && let Some(display_name) = store.display_name.take() {
        store.name = display_name;
    }
}

async fn branches(
    client: &ApiClient,
    store: Uuid,
    command: BranchesCommand,
    json: bool,
) -> anyhow::Result<Value> {
    Ok(match command {
        BranchesCommand::List(page) => {
            serde_json::to_value(client.kv2_branches(store, page.after, page.limit).await?)?
        }
        BranchesCommand::Create(configuration) => {
            let (client, seed) = client.creation_attempt(configuration.id.is_none())?;
            let id = configuration.id.unwrap_or_else(|| seed.id("kv-branch"));
            let result = client.kv2_create_branch(store, BranchRequestBody {
                id,
                name: configuration.name,
                region: configuration.region,
                batch_window_ms: configuration.batch_window_ms,
            }).await.map_err(|error|creation_error(error,id,None)).with_context(|| format!("branch creation request store={store} id={id}; no automatic retry; reuse the ID with the identical request if retrying"))?;
            anyhow::ensure!(
                result.id == id && result.store_id == store,
                "platform returned different Store or branch IDs for branch request store={store} id={id}"
            );
            serde_json::to_value(result)?
        }
        BranchesCommand::Info { id } => serde_json::to_value(client.kv2_branch(store, id).await?)?,
        BranchesCommand::Delete { id, force } => {
            super::remote::confirm_deletion("branch", &id.to_string(), force, json)?;
            serde_json::to_value(client.kv2_delete_branch(store, id).await?)?
        }
        BranchesCommand::Fork { source, name, id } => {
            let (client, seed) = client.creation_attempt(id.is_none())?;
            let id = id.unwrap_or_else(|| seed.id("kv-fork"));
            let result = client.kv2_fork(store, source, ForkRequestBody { id, name }).await
                .map_err(|error|creation_error(error,id,None)).with_context(|| format!("fork request store={store} source={source} id={id}; no automatic retry; reuse the ID with the identical request if retrying"))?;
            anyhow::ensure!(
                result.id == id && result.store_id == store,
                "platform returned different Store or branch IDs for branch request store={store} id={id}"
            );
            serde_json::to_value(result)?
        }
        BranchesCommand::BatchWindow { id, milliseconds } => {
            serde_json::to_value(client.kv2_batch_window(store, id, milliseconds).await?)?
        }
    })
}

fn binary_input(input: String, base64: bool) -> anyhow::Result<String> {
    const MAX_BYTES: usize = 1_048_576;
    if base64 {
        anyhow::ensure!(
            input.len() <= MAX_BYTES.div_ceil(3) * 4,
            "binary input exceeds 1 MiB"
        );
        let bytes = BASE64_STANDARD
            .decode(&input)
            .context("input must be canonical padded base64")?;
        anyhow::ensure!(bytes.len() <= MAX_BYTES, "binary input exceeds 1 MiB");
        anyhow::ensure!(
            BASE64_STANDARD.encode(&bytes) == input,
            "input must be canonical padded base64"
        );
        Ok(input)
    } else {
        anyhow::ensure!(input.len() <= MAX_BYTES, "binary input exceeds 1 MiB");
        Ok(BASE64_STANDARD.encode(input.as_bytes()))
    }
}

fn durability(durable: bool) -> Option<RequestRequestBodyObject2Durability> {
    Some(if durable {
        RequestRequestBodyObject2Durability::ExplicitDurable
    } else {
        RequestRequestBodyObject2Durability::Buffered
    })
}

fn replacement_record(
    metadata: Option<String>,
    expires_at: Option<String>,
) -> anyhow::Result<RequestRequestBodyObject2Record> {
    let metadata = metadata
        .map(|text| {
            let value: Value =
                serde_json::from_str(&text).context("--metadata must be a JSON object")?;
            anyhow::ensure!(value.is_object(), "--metadata must be a JSON object");
            binary_input(text, false)
        })
        .transpose()?;
    let expires_at_us = expires_at
        .map(|text| {
            let instant = chrono::DateTime::parse_from_rfc3339(&text)
                .context("--expires-at must be an RFC 3339 timestamp")?;
            let micros = instant.timestamp_micros();
            anyhow::ensure!(
                micros >= 0,
                "--expires-at must be on or after the Unix epoch"
            );
            Ok::<_, anyhow::Error>(micros.to_string())
        })
        .transpose()?;
    Ok(RequestRequestBodyObject2Record {
        metadata,
        expires_at_us,
    })
}

fn data_request(command: DataCommand) -> anyhow::Result<RequestRequestBody> {
    Ok(match command {
        DataCommand::Get(key) => RequestRequestBody::Object(RequestRequestBodyObject {
            key: binary_input(key.key, key.base64)?,
            ..Default::default()
        }),
        DataCommand::Put {
            key,
            value,
            durable,
            replace,
            metadata,
            expires_at,
        } => RequestRequestBody::Object2(RequestRequestBodyObject2 {
            key: binary_input(key.key, key.base64)?,
            value: binary_input(value, key.base64)?,
            durability: durability(durable),
            record: replace
                .then(|| replacement_record(metadata, expires_at))
                .transpose()?,
            ..Default::default()
        }),
        DataCommand::Delete { key, durable } => {
            RequestRequestBody::Object3(RequestRequestBodyObject3 {
                key: binary_input(key.key, key.base64)?,
                durability: durability(durable),
                ..Default::default()
            })
        }
        DataCommand::Keys {
            prefix,
            after,
            base64,
            limit,
            max_bytes,
        } => RequestRequestBody::Object4(RequestRequestBodyObject4 {
            prefix: binary_input(prefix, base64)?,
            after: after.map(|value| binary_input(value, base64)).transpose()?,
            limit,
            max_bytes,
            ..Default::default()
        }),
        DataCommand::Flush => RequestRequestBody::Operation(Default::default()),
        DataCommand::Stats => RequestRequestBody::Operation2(Default::default()),
    })
}
