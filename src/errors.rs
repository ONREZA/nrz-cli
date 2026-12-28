use serde::Serialize;

use crate::output;

#[derive(Debug)]
pub(crate) struct CliError {
    pub(crate) code: String,
    pub(crate) message: String,
    pub(crate) phase: Option<output::Phase>,
    pub(crate) retryable: bool,
    pub(crate) details: Option<serde_json::Value>,
    pub(crate) hint: Option<String>,
    source: Option<Box<dyn std::error::Error + Send + Sync + 'static>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CliErrorJson<'a> {
    pub(crate) error: &'a str,
    pub(crate) code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) phase: Option<&'a str>,
    #[serde(skip_serializing_if = "is_false")]
    pub(crate) retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) details: Option<&'a serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) hint: Option<&'a str>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl CliError {
    pub(crate) fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        let code = code.into();
        debug_assert!(!code.is_empty(), "CliError code must be non-empty");
        Self {
            code,
            message: message.into(),
            phase: None,
            retryable: false,
            details: None,
            hint: None,
            source: None,
        }
    }

    pub(crate) fn phase(mut self, phase: output::Phase) -> Self {
        self.phase = Some(phase);
        self
    }

    pub(crate) fn details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub(crate) fn into_anyhow(self) -> anyhow::Error {
        anyhow::Error::new(self)
    }

    pub(crate) fn with_source(mut self, error: anyhow::Error) -> Self {
        self.source = Some(error.into_boxed_dyn_error());
        self
    }

    pub(crate) fn json(&self) -> CliErrorJson<'_> {
        CliErrorJson {
            error: &self.message,
            code: &self.code,
            phase: self.phase.map(|phase| phase.as_str()),
            retryable: self.retryable,
            details: self.details.as_ref(),
            hint: self.hint.as_deref(),
        }
    }

    pub(crate) fn phase_name(&self) -> &'static str {
        self.phase.map(|phase| phase.as_str()).unwrap_or("error")
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, "\n\n{hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for CliError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}

pub(crate) fn required_upgrade(error: &anyhow::Error) -> Option<CliError> {
    let api = error.downcast_ref::<crate::api::StructuredApiError>()?;
    if api.status != reqwest::StatusCode::UPGRADE_REQUIRED || api.code != "CLI_UPDATE_REQUIRED" {
        return None;
    }
    // Never print arbitrary response details or execute a command supplied by a server.
    let mut details = serde_json::json!({"upgradeCommand": "nrz upgrade"});
    let message = if let Some(version) = api
        .details
        .as_ref()
        .and_then(|d| d["requiredVersion"].as_str())
        .filter(|s| {
            s.len() <= 32
                && s.split('.').count() == 3
                && s.split('.')
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        }) {
        details["requiredVersion"] = version.into();
        format!("This command requires nrz {version} or newer.")
    } else {
        "This command requires a newer version of nrz.".into()
    };
    Some(
        CliError::new(&api.code, message)
            .details(details)
            .hint("Run nrz upgrade."),
    )
}

pub(crate) fn find_cli_error(err: &anyhow::Error) -> Option<&CliError> {
    err.chain()
        .find_map(|cause| cause.downcast_ref::<CliError>())
}

pub(crate) fn request_details(
    api: &crate::api::StructuredApiError,
    message: &mut String,
) -> serde_json::Value {
    let mut details = serde_json::json!({});

    if let Some(id) = api
        .details
        .as_ref()
        .and_then(|value| value["requestId"].as_str())
        .filter(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
    {
        details["requestId"] = id.into();
        message.push_str(&format!(" Request ID: {id}."));
    }
    details
}

pub(crate) fn pending_approval(error: &anyhow::Error) -> Option<(uuid::Uuid, &str)> {
    let api = error
        .chain()
        .find_map(|e| e.downcast_ref::<crate::api::StructuredApiError>())?;
    let details = api.details.as_ref()?;
    if api.status != reqwest::StatusCode::CONFLICT || details["reason"] != "APPROVAL_REQUIRED" {
        return None;
    }
    let id = uuid::Uuid::parse_str(details["requestId"].as_str()?).ok()?;
    let digest = details["digest"].as_str()?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((id, digest))
}

pub(crate) fn approval_required(error: &anyhow::Error) -> Option<CliError> {
    let (id, digest) = pending_approval(error)?;
    Some(CliError::new("APPROVAL_REQUIRED", format!(
        "Approval required for {id} (digest {digest}). After approval, repeat the same command with --access-request-id {id}."
    )).details(serde_json::json!({"requestId":id,"digest":digest})))
}
