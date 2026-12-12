use std::io::IsTerminal;
use std::time::Duration;

use nrz_api::{Activity200Response, Activity200ResponseState};
use reqwest::StatusCode;

use crate::api::{ApiClient, StructuredApiError};
use crate::output::{self, Phase};

const AUTOMATION_MARKERS: &[&str] = &[
    "NRZ_RUNNER",
    "CI",
    "CONTINUOUS_INTEGRATION",
    "GITHUB_ACTIONS",
    "GITLAB_CI",
    "JENKINS_URL",
    "BUILDKITE",
    "CIRCLECI",
    "TF_BUILD",
];

const ACTIVITY_TIMEOUT: Duration = Duration::from_secs(1);

pub(super) fn should_report_activity(
    slug: &str,
    json: bool,
    terminal: bool,
    has_env: impl Fn(&str) -> bool,
) -> bool {
    !slug.is_empty() && !json && terminal && !AUTOMATION_MARKERS.iter().any(|key| has_env(key))
}

pub(super) async fn report(client: &ApiClient, slug: &str, json: bool) {
    if !should_report_activity(slug, json, std::io::stdin().is_terminal(), |key| {
        std::env::var_os(key).is_some()
    }) {
        return;
    }

    match tokio::time::timeout(ACTIVITY_TIMEOUT, record_for_profile(client, slug)).await {
        Ok(Ok((current_slug, response)))
            if response.state == Activity200ResponseState::Suspended =>
        {
            let deadline = response
                .delete_at
                .map(|date| {
                    format!(
                        " Resources will be deleted from {}.",
                        date.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
                    )
                })
                .unwrap_or_default();
            output::warn(
                false,
                format!(
                    "Workspace {} was suspended for inactivity.{deadline} Run `nrz workspace resume --workspace {}` to resume it.",
                    output::terminal_line(&current_slug),
                    output::terminal_line(slug),
                ),
                Phase::Workspace,
            );
        }
        Ok(Ok(_)) => {}
        Ok(Err(_)) | Err(_) => output::warn(
            false,
            "Could not record this workspace visit. Open the workspace in the ONREZA console to check its inactivity status.",
            Phase::Workspace,
        ),
    }
}

async fn record_for_profile(
    client: &ApiClient,
    saved_slug: &str,
) -> anyhow::Result<(String, Activity200Response)> {
    match client.record_hobby_activity(saved_slug).await {
        Ok(response) => Ok((saved_slug.to_owned(), response)),
        Err(error) if may_be_renamed(&error) => {
            // A reused slug may resolve to a workspace that this token cannot access.
            let (current_slug, _) = client.workspace_for_token().await?;
            if current_slug == saved_slug {
                return Err(error);
            }
            let response = client.record_hobby_activity(&current_slug).await?;
            Ok((current_slug, response))
        }
        Err(error) => Err(error),
    }
}

fn may_be_renamed(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<StructuredApiError>()
        .is_some_and(|error| matches!(error.status, StatusCode::NOT_FOUND | StatusCode::FORBIDDEN))
}

#[cfg(test)]
#[path = "hobby_activity_tests.rs"]
mod tests;
