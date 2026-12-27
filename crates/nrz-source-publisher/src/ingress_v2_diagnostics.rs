use super::unsupported_alpn;
use iroh::endpoint::{ConnectWithOptsError, ConnectingError, ConnectionError};
use serde::Serialize;
use std::{fmt, time::Duration};
use tokio::time::Instant;
use uuid::Uuid;

/// This operation's provider retired before attempting to write its initial Open.
#[derive(Debug, thiserror::Error)]
#[error("{diagnostic}")]
pub struct OpenNotSent {
    pub(super) operation_id: Uuid,
    pub(super) diagnostic: PreOpenDiagnostic,
}

impl OpenNotSent {
    pub fn operation_id(&self) -> Uuid {
        self.operation_id
    }

    pub fn diagnostic(&self) -> &PreOpenDiagnostic {
        &self.diagnostic
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PreOpenStage {
    EndpointBind,
    TransferParameters,
    TargetValidation,
    GrantValidation,
    OpeningDeadline,
    ConnectSetup,
    QuicHandshake,
    Alpn,
    PeerVerification,
    OpenStream,
    RetryDelay,
}

impl fmt::Display for PreOpenStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EndpointBind => "endpoint bind",
            Self::TransferParameters => "transfer parameters",
            Self::TargetValidation => "target validation",
            Self::GrantValidation => "grant validation",
            Self::OpeningDeadline => "opening deadline",
            Self::ConnectSetup => "connect setup",
            Self::QuicHandshake => "QUIC handshake",
            Self::Alpn => "ALPN negotiation",
            Self::PeerVerification => "peer verification",
            Self::OpenStream => "bidirectional stream open",
            Self::RetryDelay => "retry delay",
        })
    }
}

/// Allowlisted pre-Open observations. Transport strings and addresses are never serialized.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreOpenDiagnostic {
    #[serde(skip_serializing_if = "Option::is_none")]
    operation_id: Option<Uuid>,
    opening_attempts: u32,
    max_opening_attempts: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    opening_budget_ms: Option<u128>,
    #[serde(skip_serializing_if = "Option::is_none")]
    operation_budget_ms: Option<u128>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_attempt_ms: Option<u128>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint_close_ms: Option<u128>,
    failures: Vec<PreOpenFailure>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PreOpenFailure {
    stage: PreOpenStage,
    reason: &'static str,
    attempt: u32,
    elapsed_ms: u128,
    stage_elapsed_ms: u128,
}

impl PreOpenFailure {
    pub(super) fn handshake_timed_out(&self) -> bool {
        self.stage == PreOpenStage::QuicHandshake
            && matches!(self.reason, "deadline_elapsed" | "connection_timed_out")
    }
}

impl PreOpenDiagnostic {
    pub fn before_connect(
        operation_id: Option<Uuid>,
        stage: PreOpenStage,
        reason: &'static str,
        elapsed: Duration,
    ) -> Self {
        Self {
            operation_id,
            opening_attempts: 0,
            max_opening_attempts: 0,
            opening_budget_ms: None,
            operation_budget_ms: None,
            max_attempt_ms: None,
            endpoint_close_ms: None,
            failures: vec![PreOpenFailure {
                stage,
                reason,
                attempt: 0,
                elapsed_ms: elapsed.as_millis(),
                stage_elapsed_ms: elapsed.as_millis(),
            }],
        }
    }

    pub fn quic_handshake_timed_out(&self) -> bool {
        self.failures
            .last()
            .is_some_and(PreOpenFailure::handshake_timed_out)
    }
}

impl fmt::Display for PreOpenDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let first = &self.failures[0];
        write!(
            f,
            "Source V2 transfer failed before sending Open ({} / {}",
            first.stage, first.reason
        )?;
        let last = &self.failures[self.failures.len() - 1];
        if (last.stage, last.reason) != (first.stage, first.reason) {
            write!(f, ", ended at {} / {}", last.stage, last.reason)?;
        }
        write!(
            f,
            ", {} ms, {}/{} opening attempts)",
            last.elapsed_ms, self.opening_attempts, self.max_opening_attempts,
        )?;
        if let Some(operation_id) = self.operation_id {
            write!(f, " for source operation {operation_id}")?;
        }
        Ok(())
    }
}

impl std::error::Error for PreOpenDiagnostic {}

pub(super) struct OpeningProgress {
    pub(super) stage: PreOpenStage,
    started: Instant,
    pub(super) stage_started: Instant,
    attempt: u32,
    max_attempts: u32,
    // At most an ALPN fallback and one failure per fast opening attempt.
    pub(super) failures: Vec<PreOpenFailure>,
}

impl OpeningProgress {
    pub(super) fn new(max_attempts: u32) -> Self {
        let started = Instant::now();
        Self {
            stage: PreOpenStage::TargetValidation,
            started,
            stage_started: started,
            attempt: 0,
            max_attempts,
            failures: Vec::new(),
        }
    }

    pub(super) fn begin_attempt(&mut self) {
        self.attempt += 1;
        self.enter(PreOpenStage::ConnectSetup);
    }

    pub(super) fn enter(&mut self, stage: PreOpenStage) {
        self.stage = stage;
        self.stage_started = Instant::now();
    }

    pub(super) fn record(&mut self, error: &anyhow::Error) -> &PreOpenFailure {
        let (stage, reason) = if unsupported_alpn(error.as_ref()) {
            (PreOpenStage::Alpn, "unsupported_alpn")
        } else {
            (self.stage, failure_reason(self.stage, error))
        };
        let now = Instant::now();
        self.failures.push(PreOpenFailure {
            stage,
            reason,
            attempt: self.attempt,
            elapsed_ms: (now - self.started).as_millis(),
            stage_elapsed_ms: (now - self.stage_started).as_millis(),
        });
        self.failures.last().expect("failure just recorded")
    }

    pub(super) fn finish(
        self,
        operation_id: Uuid,
        opening_deadline: Instant,
        deadline: Instant,
        max_attempt: Option<Duration>,
        endpoint_close: Duration,
    ) -> PreOpenDiagnostic {
        PreOpenDiagnostic {
            operation_id: Some(operation_id),
            opening_attempts: self.attempt,
            max_opening_attempts: self.max_attempts,
            opening_budget_ms: Some(
                opening_deadline
                    .saturating_duration_since(self.started)
                    .as_millis(),
            ),
            operation_budget_ms: Some(deadline.saturating_duration_since(self.started).as_millis()),
            max_attempt_ms: max_attempt.map(|budget| budget.as_millis()),
            endpoint_close_ms: Some(endpoint_close.as_millis()),
            failures: self.failures,
        }
    }
}

pub(super) fn failure_reason(stage: PreOpenStage, error: &anyhow::Error) -> &'static str {
    if error.is::<tokio::time::error::Elapsed>() || error.is::<super::OpeningDeadlineElapsed>() {
        return "deadline_elapsed";
    }
    for cause in error.chain() {
        if let Some(error) = cause.downcast_ref::<ConnectWithOptsError>() {
            return match error {
                ConnectWithOptsError::SelfConnect { .. } => "self_connect",
                ConnectWithOptsError::NoAddress { .. } => "address_unavailable",
                ConnectWithOptsError::LocallyRejected { .. } => "locally_rejected",
                ConnectWithOptsError::EndpointClosed { .. } => "endpoint_closed",
                _ => "connect_setup_failed",
            };
        }
        if let Some(ConnectingError::HandshakeFailure { .. }) = cause.downcast_ref() {
            return "peer_authentication_failed";
        }
        if let Some(error) = cause.downcast_ref::<ConnectionError>() {
            return match error {
                ConnectionError::TimedOut => "connection_timed_out",
                ConnectionError::Reset => "connection_reset",
                ConnectionError::ApplicationClosed(close)
                    if close.error_code == super::NO_LIVE_OWNER_CLOSE_CODE =>
                {
                    "no_live_owner"
                }
                ConnectionError::ApplicationClosed(_) | ConnectionError::ConnectionClosed(_) => {
                    "connection_closed"
                }
                _ => "transport_error",
            };
        }
    }
    match stage {
        PreOpenStage::EndpointBind => "bind_failed",
        PreOpenStage::TargetValidation => "invalid_target",
        PreOpenStage::GrantValidation => "invalid_grant",
        PreOpenStage::OpeningDeadline => "admission_expired",
        PreOpenStage::Alpn => "unsupported_alpn",
        PreOpenStage::PeerVerification => "peer_mismatch",
        _ => "operation_failed",
    }
}
