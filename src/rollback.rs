use std::path::Path;

use anyhow::{Context, ensure};
use serde::Serialize;

use crate::api::ApiClient;
use crate::auth;
use crate::cli::RollbackArgs;
use crate::deployments::truncate_id;
use crate::execution_context;
use crate::output;
use nrz::config;
use nrz::config::ProjectConfig;
use nrz_api::ActivateReleaseRequestBodyExpectedTargetKind as TargetKind;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActivationOutput {
    environment_id: String,
    operation_id: String,
    release_id: String,
    desired_generation: String,
    status: String,
    finish_observation_early: bool,
}

pub async fn run(
    args: RollbackArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    ensure!(
        args.list || args.release_id.is_some() || args.composition_id.is_some(),
        "select --release-id, --composition-id, or --list"
    );
    let client = auth::connect_workflow(token, workspace, json, output::Phase::Rollback).await?;
    let project_id = config::resolve_project_id(args.project_id.as_deref(), config)?;
    let context = execution_context::resolve_for_service_mutation(
        &client,
        &project_id,
        Path::new(&args.dir),
        args.environment.as_deref(),
        None,
        args.service_id.as_deref(),
    )
    .await
    .context("failed to resolve rollback environment")?;
    let environment_id = context.product_environment_id;

    if args.list {
        let serving = client
            .approved_step(async |api| api.environment_serving(&environment_id).await)
            .await?;
        let page = client
            .approved_step(async |api| {
                api.environment_releases_page(
                    &environment_id,
                    nrz_api::GetV1environmentsByIdReleasesRequestQuery {
                        limit: Some("100".into()),
                        before_created_at: args
                            .before_created_at
                            .as_deref()
                            .map(str::parse)
                            .transpose()
                            .context("invalid release cursor timestamp")?,
                        before_release_id: args.before_release_id,
                        before_composition_created_at: args
                            .before_composition_created_at
                            .as_deref()
                            .map(str::parse)
                            .transpose()
                            .context("invalid composition cursor timestamp")?,
                        before_composition_id: args.before_composition_id,
                    },
                )
                .await
            })
            .await?;
        if json {
            output::json_output(&serde_json::json!({
                "environmentId": environment_id,
                "observedReleaseId": serving.observed.release_id,
                "desiredGeneration": serving.desired.generation,
                "releases": page.releases,
                "compositions": page.compositions,
                "nextCursor": page.next_cursor,
                "nextCompositionCursor": page.next_composition_cursor,
            }));
        } else {
            eprintln!("Retained releases for {}:", context.environment_name);
            for release in &page.releases {
                let marker = if Some(release.release_id) == serving.observed.release_id {
                    " (observed active)"
                } else {
                    ""
                };
                eprintln!(
                    "  {}  {}{}",
                    release.release_id,
                    release.created_at.to_rfc3339(),
                    marker,
                );
            }
            for composition in &page.compositions {
                eprintln!(
                    "  Composition {}  {}",
                    composition.composition_id,
                    composition.created_at.to_rfc3339()
                );
                for component in &composition.components {
                    eprintln!(
                        "    Service {} → deployment {} / runtime {} ({:?}:{})",
                        component.service_id,
                        component.deployment_id,
                        component.runtime_release_id,
                        component.content_digest.algorithm,
                        component.content_digest.value
                    );
                }
            }
            if let Some(cursor) = &page.next_cursor {
                eprintln!(
                    "More scalar releases: --before-created-at {} --before-release-id {}",
                    cursor.created_at.to_rfc3339(),
                    cursor.release_id
                );
            }
            if let Some(cursor) = &page.next_composition_cursor {
                eprintln!(
                    "More compositions: --before-composition-created-at {} --before-composition-id {}",
                    cursor.created_at.to_rfc3339(),
                    cursor.composition_id
                );
            }
        }
        return Ok(());
    }

    if let Some(command) = client.approval_command() {
        let project = project_id.parse::<uuid::Uuid>()?;
        anyhow::ensure!(
            command == format!("POST /v1/projects/{project}/execution-context/resolve")
                || command == format!("GET /v1/environments/{environment_id}/serving")
                || command
                    == format!("POST /v1/environments/{environment_id}/actions/activate-release"),
            "This approval cannot activate a release for this environment."
        );
    }
    let activation = activate_release(&client, &environment_id, &args).await?;
    let output_row = ActivationOutput {
        environment_id,
        operation_id: activation.operation_id.to_string(),
        release_id: activation.release_id.to_string(),
        desired_generation: activation.desired_generation,
        status: activation.status,
        finish_observation_early: args.finish_observation_early,
    };
    if json {
        output::json_output(&output_row);
    } else {
        output::success(
            false,
            format!("Release activation requested ({})", output_row.status),
            output::Phase::Rollback,
        );
        eprintln!(
            "  {} {} → {}",
            console::style("Activation:").dim(),
            truncate_id(&output_row.operation_id, 8),
            truncate_id(&output_row.release_id, 8),
        );
    }
    Ok(())
}

pub(crate) async fn activate_release(
    client: &ApiClient,
    environment_id: &str,
    args: &RollbackArgs,
) -> anyhow::Result<nrz_api::ActivateRelease202Response> {
    let (release_id, target_kind) =
        match (args.release_id.as_deref(), args.composition_id.as_deref()) {
            (Some(id), None) => (id, TargetKind::Release),
            (None, Some(id)) => (id, TargetKind::Composition),
            _ => anyhow::bail!("select exactly one retained target"),
        };
    let expected_environment: uuid::Uuid =
        environment_id.parse().context("invalid environment ID")?;
    let requested_release: uuid::Uuid = release_id.parse().context("invalid release ID")?;
    let serving = client
        .approved_step(async |api| api.environment_serving(environment_id).await)
        .await?;
    ensure!(
        serving.environment_id == expected_environment,
        "serving response refers to another environment"
    );
    let command = format!("POST /v1/environments/{expected_environment}/actions/activate-release");
    let (activation, key) = client.for_command(&command)?.creation_key(None, &command)?;
    let result = activation
        .approved_step(async |api| {
            api.activate_environment_release(
                environment_id,
                release_id,
                target_kind.clone(),
                serving.desired.generation.clone(),
                key.to_string(),
                args.finish_observation_early,
            )
            .await
        })
        .await
        .context("failed to request environment release activation")?;
    ensure!(
        result.release_id == requested_release,
        "activation response refers to another release"
    );
    Ok(result)
}
