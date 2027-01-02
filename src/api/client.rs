use std::time::Duration;

use anyhow::Context;
use reqwest::header::{HeaderMap, HeaderValue};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct ApiError {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    code: Option<ApiErrorCode>,
    #[serde(default)]
    #[serde(alias = "retryAfterSeconds")]
    retry_after_seconds: Option<u64>,
    #[serde(default)]
    details: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ApiErrorCode {
    String(String),
    Number(serde_json::Number),
}

impl ApiErrorCode {
    fn into_string(self) -> String {
        match self {
            Self::String(value) => value,
            Self::Number(value) => value.to_string(),
        }
    }
}

/// Structured API error preserving code and details for downstream consumers.
/// Used to emit structured error lines in JSON mode (e.g., LIMIT_EXCEEDED with limit details).
#[derive(Debug)]
pub struct StructuredApiError {
    pub status: reqwest::StatusCode,
    pub code: String,
    pub message: String,
    pub retry_after_seconds: Option<u64>,
    pub details: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ApiRetry {
    pub(crate) retry_after: Option<Duration>,
}

pub(crate) fn classify_api_retry(error: &anyhow::Error) -> Option<ApiRetry> {
    if let Some(error) = error.downcast_ref::<StructuredApiError>() {
        let retryable = error.status == reqwest::StatusCode::REQUEST_TIMEOUT
            || error.status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || error.status.is_server_error()
            || matches!(
                error.code.as_str(),
                "OPERATION_IN_PROGRESS" | "SERVICE_UNAVAILABLE" | "TOO_MANY_REQUESTS"
            );
        return retryable.then_some(ApiRetry {
            retry_after: error.retry_after_seconds.map(Duration::from_secs),
        });
    }
    error
        .chain()
        .any(|cause| {
            // The headers can arrive before a connection is lost. A body
            // read error is distinct from an incompatible JSON contract.
            matches!(
                cause.downcast_ref::<nrz_api::DiagnosticsError>(),
                Some(nrz_api::DiagnosticsError::BodyReadError(_))
            ) || cause
                .downcast_ref::<reqwest::Error>()
                .is_some_and(|error| error.is_timeout() || error.is_connect() || error.is_request())
        })
        .then_some(ApiRetry { retry_after: None })
}

impl std::fmt::Display for StructuredApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "API error ({} {}): {}",
            self.status.as_u16(),
            self.code,
            self.message
        )
    }
}

impl std::error::Error for StructuredApiError {}

static ACCESS_REQUEST_ID: std::sync::OnceLock<uuid::Uuid> = std::sync::OnceLock::new();

#[derive(Debug)]
struct ApprovedCommand {
    header: HeaderValue,
    executed: bool,
    service: Option<uuid::Uuid>,
    status_wait: bool,
}

static ACCESS_COMMAND: std::sync::OnceLock<ApprovedCommand> = std::sync::OnceLock::new();

pub(crate) fn approved_service() -> Option<uuid::Uuid> {
    ACCESS_COMMAND.get().and_then(|command| command.service)
}

pub(crate) fn resuming_executed_admission() -> bool {
    ACCESS_COMMAND.get().is_some_and(|command| command.executed)
}

// A deployment performs several reads and writes. Bind the retry ID only to
// the approved HTTP operation, preserving its original request-body digest.
pub(crate) async fn bind_access_command(
    id: uuid::Uuid,
    token: &str,
    receipt_command: Option<&str>,
) -> anyhow::Result<()> {
    let reply = ApiClient::with_request(token, None, None)?
        .platform()?
        .get_v1access_approvals_by_id(nrz_api::GetV1accessApprovalsByIdRequest {
            path: nrz_api::GetV1accessApprovalsByIdRequestPath { id },
        })
        .await?;
    let data: serde_json::Value = ensure_success(reply).await?.json().await?;
    let command = data["command"]
        .as_str()
        .filter(|command| {
            data["id"] == id.to_string()
                && (matches!(data["status"].as_str(), Some("pending" | "approved"))
                    || (data["status"] == "executed" && receipt_command == Some(*command)))
        })
        .filter(|command| {
            command.split_once(' ').is_some_and(|(verb, path)| {
                matches!(verb, "GET" | "POST" | "PATCH" | "DELETE" | "PUT") && path.starts_with('/')
            })
        })
        .context("Approval request is not available for this command")?;
    ACCESS_COMMAND
        .set(ApprovedCommand {
            header: HeaderValue::from_str(command)?,
            executed: data["status"] == "executed",
            status_wait: data["consequences"]
                .as_array()
                .is_some_and(|entries| entries.iter().any(|entry| entry == r#"query.wait "1""#)),
            // The public review includes this typed parameter for context
            // resolution. Routing never replaces the server's digest check.
            service: data["consequences"].as_array().and_then(|entries| {
                entries.iter().find_map(|value| {
                    let id = value.as_str()?.strip_prefix("body.serviceId ")?;
                    serde_json::from_str(id).ok()
                })
            }),
        })
        .expect("one CLI invocation");
    Ok(())
}

pub(crate) fn set_access_request_id(id: uuid::Uuid) {
    ACCESS_REQUEST_ID.set(id).expect("one CLI invocation");
}

#[derive(Clone)]
pub struct ApiClient {
    client: reqwest::Client,
    base_url: String,
    command_headers: std::sync::Arc<HeaderMap>,
    pub(super) wait: Option<super::approval::Wait>,
}

impl ApiClient {
    pub(super) fn base_url(&self) -> &str {
        &self.base_url
    }

    pub(super) fn http_client(&self) -> &reqwest::Client {
        &self.client
    }

    pub(crate) fn with_http_client(
        base_url: String,
        client: reqwest::Client,
    ) -> anyhow::Result<Self> {
        nrz_api::PlatformClient::with_client(&base_url, client.clone())?;
        Ok(Self {
            base_url,
            client,
            command_headers: Default::default(),
            wait: None,
        })
    }
    pub fn anonymous() -> anyhow::Result<Self> {
        let base_url = resolve_base_url();
        let mut headers = HeaderMap::new();
        headers.insert(
            "User-Agent",
            HeaderValue::from_str(&format!("nrz-cli/{}", env!("CARGO_PKG_VERSION")))?,
        );

        headers.insert(
            "X-Nrz-Cli-Version",
            HeaderValue::from_static(env!("CARGO_PKG_VERSION")),
        );
        let client = build_api_http_client(headers)?;

        Self::with_http_client(base_url, client)
    }

    pub fn authenticated(token: &str) -> anyhow::Result<Self> {
        Self::with_request(
            token,
            ACCESS_REQUEST_ID.get().copied(),
            ACCESS_COMMAND.get().map(|command| &command.header),
        )
    }

    pub(crate) fn approval_command(&self) -> Option<&str> {
        self.command_headers.get("X-Access-Command")?.to_str().ok()
    }

    pub(crate) fn approved_status_wait(&self, deployment_id: &str) -> bool {
        self.approval_command().is_some_and(|command| {
            command == format!("GET /v1/deployments/{deployment_id}/status")
                && ACCESS_COMMAND
                    .get()
                    .is_some_and(|command| command.status_wait)
        })
    }

    pub(crate) fn replay_only(&self) -> anyhow::Result<Self> {
        let mut next = self.clone();
        let headers = std::sync::Arc::make_mut(&mut next.command_headers);
        headers.insert("X-Nrz-Replay-Only", HeaderValue::from_static("1"));
        next.client = build_api_http_client(headers.clone())?;
        Ok(next)
    }

    // Polls are independent operations even when the path stays the same.
    // Keep credentials, automatic review and deadlines, dropping the prior vote.
    pub(crate) fn after_approval(&self) -> anyhow::Result<Self> {
        let mut next = self.clone();
        if self.command_headers.contains_key("X-Access-Request-Id") {
            let headers = std::sync::Arc::make_mut(&mut next.command_headers);
            headers.remove("X-Access-Request-Id");
            headers.remove("X-Access-Command");
            next.client = build_api_http_client(headers.clone())?;
        }
        Ok(next)
    }

    pub(crate) fn polling(&self) -> anyhow::Result<impl FnMut() -> Self> {
        let mut first = Some(self.clone());
        let next = self.after_approval()?;
        Ok(move || first.take().unwrap_or_else(|| next.clone()))
    }

    pub(super) fn with_request(
        token: &str,
        request_id: Option<uuid::Uuid>,
        command: Option<&HeaderValue>,
    ) -> anyhow::Result<Self> {
        Self::with_request_at(resolve_base_url(), token, request_id, command)
    }

    pub(super) fn with_request_at(
        base_url: String,
        token: &str,
        request_id: Option<uuid::Uuid>,
        command: Option<&HeaderValue>,
    ) -> anyhow::Result<Self> {
        let mut headers = HeaderMap::new();
        headers.insert(
            "User-Agent",
            HeaderValue::from_str(&format!("nrz-cli/{}", env!("CARGO_PKG_VERSION")))?,
        );
        if let Some(command) = command {
            headers.insert("X-Access-Command", command.clone());
        }
        if let Some(id) = request_id {
            headers.insert(
                "X-Access-Request-Id",
                HeaderValue::from_str(&id.to_string())?,
            );
        }
        headers.insert(
            "X-API-Key",
            HeaderValue::from_str(token).context("invalid token format")?,
        );

        headers.insert(
            "X-Nrz-Cli-Version",
            HeaderValue::from_static(env!("CARGO_PKG_VERSION")),
        );
        let mut client = Self::with_http_client(base_url, build_api_http_client(headers.clone())?)?;
        client.command_headers = headers.into();
        Ok(client)
    }

    // A resumed workflow may already have used its vote on a prerequisite.
    // Allocate a fresh request identity for the next command in that case.
    pub(crate) fn for_command(&self, command: &str) -> anyhow::Result<Self> {
        if self.approval_command().is_some_and(|step| step != command) {
            self.after_approval()
        } else {
            Ok(self.clone())
        }
    }

    pub(crate) fn creation_key(
        &self,
        key: Option<uuid::Uuid>,
        command: &str,
    ) -> anyhow::Result<(Self, uuid::Uuid)> {
        if let Some(key) = key {
            return Ok((self.clone(), key));
        }
        if let Some(approved) = self.approval_command() {
            anyhow::ensure!(
                approved == command,
                "The approval covers another step. To recover a previous attempt, supply its --idempotency-key."
            );
        }
        let (client, seed) = self.creation_attempt(true)?;
        Ok((client, seed.id(command)))
    }

    // Only the operation allocating IDs should carry this approval ID. Reads
    // before admission and polling after it have independent approval rules.
    pub(crate) fn creation_attempt(&self, generate: bool) -> anyhow::Result<(Self, CreationSeed)> {
        self.creation_attempt_at(generate, None)
    }

    pub(crate) fn creation_attempt_at(
        &self,
        generate: bool,
        date: Option<chrono::DateTime<chrono::Utc>>,
    ) -> anyhow::Result<(Self, CreationSeed)> {
        if let Some(id) = self.command_headers.get("X-Access-Request-Id") {
            return Ok((self.clone(), CreationSeed(id.to_str()?.parse()?)));
        }
        let id = date
            .and_then(|date| u64::try_from(date.timestamp()).ok())
            .map(|seconds| {
                uuid::Uuid::new_v7(uuid::Timestamp::from_unix(uuid::NoContext, seconds, 0))
            })
            .unwrap_or_else(uuid::Uuid::now_v7);
        let mut scoped = self.clone();
        if generate {
            let headers = std::sync::Arc::make_mut(&mut scoped.command_headers);
            headers.insert(
                "X-Access-Request-Id",
                HeaderValue::from_str(&id.to_string())?,
            );
            scoped.client = build_api_http_client(headers.clone())?;
        }
        Ok((scoped, CreationSeed(id)))
    }
}

// A process restarted with --access-request-id reconstructs the original
// UUIDv7s without saving input, keys or credentials. Keep the request time,
// and derive the independent random fields for each purpose.
pub(crate) struct CreationSeed(uuid::Uuid);

impl CreationSeed {
    pub(crate) fn id(&self, purpose: &str) -> uuid::Uuid {
        let mut bytes = uuid::Uuid::new_v5(&self.0, purpose.as_bytes()).into_bytes();
        bytes[..6].copy_from_slice(&self.0.as_bytes()[..6]);
        uuid::Builder::from_bytes(bytes)
            .with_version(uuid::Version::SortRand)
            .into_uuid()
    }
}

fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    raw.trim().parse::<u64>().ok().map(Duration::from_secs)
}

pub(super) fn build_api_http_client(mut headers: HeaderMap) -> anyhow::Result<reqwest::Client> {
    headers.insert("X-Nrz-Source-Relay", HeaderValue::from_static("1"));
    headers.insert(
        "X-Nrz-Runtime-Declarations",
        HeaderValue::from_static("raw-v1"),
    );
    reqwest::Client::builder()
        .default_headers(headers)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("failed to create HTTP client")
}

pub(crate) fn resolve_base_url() -> String {
    std::env::var("NRZ_API_URL").unwrap_or_else(|_| "https://api.onreza.ru".to_string())
}

pub(super) fn extract_api_error(
    status: reqwest::StatusCode,
    body: &str,
    retry_after_seconds: Option<u64>,
) -> anyhow::Error {
    if let Ok(api_err) = serde_json::from_str::<ApiError>(body) {
        let msg = api_err
            .message
            .clone()
            .or(api_err.error.clone())
            .unwrap_or_else(|| format!("HTTP {status}"));

        // Return StructuredApiError when API provides a structured error code
        if let Some(code) = api_err.code {
            return StructuredApiError {
                status,
                code: code.into_string(),
                message: msg,
                retry_after_seconds: api_err.retry_after_seconds.or(retry_after_seconds),
                details: api_err.details,
            }
            .into();
        }

        return StructuredApiError {
            status,
            code: format!("HTTP_{}", status.as_u16()),
            message: msg,
            retry_after_seconds: api_err.retry_after_seconds.or(retry_after_seconds),
            details: api_err.details,
        }
        .into();
    }
    StructuredApiError {
        status,
        code: format!("HTTP_{}", status.as_u16()),
        message: body.to_string(),
        retry_after_seconds,
        details: None,
    }
    .into()
}

pub(super) fn response_date(headers: &HeaderMap) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc2822(headers.get(reqwest::header::DATE)?.to_str().ok()?)
        .ok()
        .map(|date| date.to_utc())
}

pub(crate) async fn ensure_success(resp: reqwest::Response) -> anyhow::Result<reqwest::Response> {
    let status = resp.status();
    if !status.is_success() {
        let retry_after_seconds =
            parse_retry_after(resp.headers()).map(|duration| duration.as_secs());
        let clock = super::approval::ApprovalClock::new(response_date(resp.headers()));
        let body = resp
            .text()
            .await
            .unwrap_or_else(|e| format!("<failed to read response: {e}>"));
        let error = extract_api_error(status, &body, retry_after_seconds);
        return Err(if crate::errors::pending_approval(&error).is_some() {
            error.context(clock)
        } else {
            error
        });
    }
    Ok(resp)
}
