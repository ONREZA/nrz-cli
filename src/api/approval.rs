use std::{sync::Arc, time::Duration};

use anyhow::{Context, bail, ensure};
use chrono::{DateTime, Utc};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::{ApiClient, classify_api_retry, client::ensure_success};
use crate::{errors::pending_approval, output};

/// Keep the API clock from the approval challenge even when vote polling fails.
#[derive(Debug, Clone, Copy)]
pub(super) struct ApprovalClock {
    anchor: tokio::time::Instant,
    date: Option<DateTime<Utc>>,
}

impl std::fmt::Display for ApprovalClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Command requires approval")
    }
}

impl ApprovalClock {
    pub(super) fn new(date: Option<DateTime<Utc>>) -> Self {
        Self {
            anchor: tokio::time::Instant::now(),
            date,
        }
    }

    fn now(&self) -> anyhow::Result<DateTime<Utc>> {
        self.at(tokio::time::Instant::now())
    }

    fn at(&self, instant: tokio::time::Instant) -> anyhow::Result<DateTime<Utc>> {
        let elapsed = chrono::TimeDelta::from_std(instant.duration_since(self.anchor))?;
        self.date
            .and_then(|date| date.checked_add_signed(chrono::TimeDelta::seconds(1)))
            .and_then(|date| date.checked_add_signed(elapsed))
            .context("Cannot verify the approval deadline. The API response has a missing or invalid HTTP Date header.")
    }

    // Compare at the same instant, charging the entire GET round trip.
    // A delayed or stale response must never extend an earlier budget.
    fn observe(&mut self, sample: Self) -> anyhow::Result<DateTime<Utc>> {
        let instant = tokio::time::Instant::now();
        let prior = self.at(instant)?;
        let latest = sample.at(instant)?;
        if latest > prior {
            *self = sample;
        }
        Ok(prior.max(latest))
    }
}

#[derive(Clone)]
pub(super) struct Wait {
    token: Arc<str>,
    json: bool,
    phase: output::Phase,
    build_deadline: Option<DateTime<Utc>>,
}

#[derive(serde::Deserialize)]
struct Vote {
    id: Uuid,
    digest: String,
    status: String,
    #[serde(rename = "expiresAt")]
    expires_at: DateTime<Utc>,
}

impl Vote {
    fn approved(
        &self,
        id: Uuid,
        digest: &str,
        now: DateTime<Utc>,
        deadline: &mut DateTime<Utc>,
    ) -> anyhow::Result<bool> {
        ensure!(
            self.id == id && self.digest == digest,
            "Approval identity changed while waiting"
        );
        *deadline = (*deadline).min(self.expires_at);
        ensure!(
            now < *deadline,
            "The approval or build deadline passed while waiting for confirmation"
        );
        match self.status.as_str() {
            "approved" => Ok(true),
            "pending" => Ok(false),
            status => bail!("Approval {id} is no longer available ({status})"),
        }
    }
}

impl ApiClient {
    pub(crate) fn wait_for_approvals(
        mut self,
        token: &str,
        json: bool,
        phase: output::Phase,
    ) -> Self {
        self.wait = Some(Wait {
            token: Arc::from(token),
            json,
            phase,
            build_deadline: None,
        });
        self
    }
    pub(crate) fn with_build_deadline(&self, deadline: Option<DateTime<Utc>>) -> Self {
        let mut client = self.clone();
        if let Some(wait) = &mut client.wait {
            wait.build_deadline = deadline;
        }
        client
    }

    // Only wrap a single HTTP operation. Never replay a composite command.
    pub(crate) async fn approved_step<T>(
        &self,
        mut run: impl AsyncFnMut(&Self) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        match run(self).await {
            Err(error) if let Some(client) = self.approved_retry(&error).await? => {
                run(&client).await
            }
            result => result,
        }
    }

    async fn vote(&self, id: Uuid) -> anyhow::Result<(Vote, ApprovalClock)> {
        let anchor = tokio::time::Instant::now();
        let response = self
            .platform()?
            .get_v1access_approvals_by_id(nrz_api::GetV1accessApprovalsByIdRequest {
                path: nrz_api::GetV1accessApprovalsByIdRequestPath { id },
            })
            .await?;
        let response = ensure_success(response).await?;
        let clock = ApprovalClock {
            anchor,
            date: super::client::response_date(response.headers()),
        };
        let bytes = response
            .bytes()
            .await
            .map_err(nrz_api::DiagnosticsError::BodyReadError)?;
        Ok((serde_json::from_slice(&bytes)?, clock))
    }

    pub(crate) async fn approved_retry(
        &self,
        error: &anyhow::Error,
    ) -> anyhow::Result<Option<Self>> {
        let (Some(wait), Some((id, digest))) = (&self.wait, pending_approval(error)) else {
            return Ok(None);
        };
        let mut clock = *error
            .downcast_ref::<ApprovalClock>()
            .context("Missing approval response clock")?;
        let now = clock.now()?;
        let deadline = wait.build_deadline;
        let mut message =
            format!("Awaiting approval {id} (digest {digest}). Keep this command running.");
        if let Some(at) = deadline {
            message.push_str(&format!(
                " Build deadline {at} ({} seconds remaining); approval does not extend it.",
                (at - now).num_seconds().max(0)
            ));
        }
        if wait.json {
            output::log_info_structured(
                wait.phase.as_str(),
                &message,
                &serde_json::json!({"reason":"APPROVAL_REQUIRED","requestId":id,"digest":digest,"buildDeadline":deadline}),
            );
        } else {
            output::status(false, "~", message, wait.phase);
        }
        // Keep the approval and the retried operation on the original API.
        let request = |id| Self::with_request_at(self.base_url().to_owned(), &wait.token, id, None);
        let reader = request(None)?;
        let mut pause = Duration::from_secs(1);
        let mut until = deadline.unwrap_or_else(|| now + chrono::Duration::hours(48));
        loop {
            let remaining = (until - clock.now()?)
                .to_std()
                .context("The approval or build deadline passed while waiting for confirmation")?;
            match timeout(remaining.min(Duration::from_secs(10)), reader.vote(id)).await {
                Ok(Ok((vote, sample))) => {
                    if vote.approved(id, digest, clock.observe(sample)?, &mut until)? {
                        return Ok(Some(request(Some(id))?));
                    }
                }
                Ok(Err(error)) => {
                    let Some(retry) = classify_api_retry(&error) else {
                        return Err(error.context("Could not verify command approval"));
                    };
                    pause = retry.retry_after.unwrap_or(pause);
                }
                Err(_) => {}
            }
            sleep(pause.min((until - clock.now()?).to_std().unwrap_or_default())).await;
            pause = pause.saturating_mul(2).min(Duration::from_secs(8));
        }
    }
}

#[cfg(test)]
#[path = "approval_tests.rs"]
mod tests;
