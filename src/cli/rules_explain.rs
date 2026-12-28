use std::collections::HashMap;
use std::path::Path;

use anyhow::Context;
use nrz::config::ProjectConfig;

use super::{
    invalid_argument, parse_positive_u32, prepare_remote_context, verify_response_service,
};
use crate::cli::rules::RulesExplainArgs;
use crate::{functions, output};

pub(super) async fn run(
    args: RulesExplainArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    let request = build_request(&args, Path::new(&args.dir))?;
    let (_, ctx) =
        prepare_remote_context(&args.dir, token, workspace, config, &args.scope, json).await?;
    let result = ctx
        .client
        .explain_edge_rules(ctx.project_id, ctx.environment_id, ctx.service_id, request)
        .await
        .context("failed to explain Edge Rules")?;
    verify_response_service(Some(result.service_id), ctx.service_id)?;

    if json {
        let mut output = serde_json::to_value(result)?;
        output["projectId"] = serde_json::json!(ctx.project_id);
        output["environmentId"] = serde_json::json!(ctx.environment_id);
        output::json_output(&output);
    } else {
        eprintln!(
            "  Service {} · Environment {}",
            ctx.service_id, ctx.environment_id
        );
        if let Some(release) = result.runtime_release_id {
            eprintln!("  Runtime release {release}");
        }
        let explanation = result.explanation;
        for step in &explanation.steps {
            eprintln!(
                "    {} · {} · {} · {}",
                output::terminal_line(&step.producer),
                output::terminal_line(&step.id),
                output::terminal_line(&step.action),
                step.outcome,
            );
        }
        if explanation.steps.is_empty() {
            eprintln!("  No rules in this snapshot.");
        }
        if let Some(status) = explanation.status {
            eprintln!("  Predicted status {status}");
        }
        for (label, value) in [
            ("Location", explanation.location),
            ("Rewritten path", explanation.rewrite),
            ("Handler", explanation.handler),
        ] {
            if let Some(value) = value {
                eprintln!("  {label} {}", output::terminal_line(&value));
            }
        }
        if !explanation.unresolved.is_empty() {
            eprintln!(
                "  Requires live verification: {}",
                output::terminal_line(&explanation.unresolved.join(", ")),
            );
        }
    }

    Ok(())
}

pub(super) fn build_request(
    args: &RulesExplainArgs,
    project: &Path,
) -> anyhow::Result<nrz_api::ExplainRequestBody2> {
    let target = url::Url::parse(&args.url).context("expected an absolute HTTP or HTTPS URL")?;
    anyhow::ensure!(
        args.url.len() <= 8192
            && matches!(target.scheme(), "http" | "https")
            && target.host().is_some()
            && target.username().is_empty()
            && target.password().is_none()
            && target.fragment().is_none(),
        "expected an absolute HTTP or HTTPS URL without credentials or fragment",
    );
    let asn = args
        .asn
        .as_deref()
        .map(|value| parse_positive_u32(value, "--asn").map(i64::from))
        .transpose()?;
    let client_ip = args
        .client_ip
        .as_deref()
        .map(|value| {
            value
                .parse::<std::net::IpAddr>()
                .map(|ip| ip.to_string())
                .map_err(|_| invalid_argument("--client-ip", "expected an IPv4 or IPv6 address"))
        })
        .transpose()?;
    let edge_rules = if args.local {
        let rules = functions::load_edge_rules(project)?.ok_or_else(|| {
            output::coded_error("ONREZA_RULES_NOT_FOUND", "onreza.rules.toml not found")
        })?;
        Some(
            serde_json::from_value(rules)
                .context("local Edge Rules do not match the explain contract")?,
        )
    } else {
        None
    };
    let method = args
        .method
        .as_ref()
        .map(|method| {
            serde_json::from_value(serde_json::Value::String(method.to_ascii_uppercase()))
                .context("unsupported HTTP method")
        })
        .transpose()?;
    let country = args
        .country
        .as_ref()
        .map(|country| country.to_ascii_uppercase());
    anyhow::ensure!(
        country.as_ref().is_none_or(|value| {
            value.len() == 2 && value.bytes().all(|byte| byte.is_ascii_uppercase())
        }),
        "expected a two-letter ISO country code",
    );
    let headers = parse_headers(&args.headers)?;

    Ok(nrz_api::ExplainRequestBody2 {
        url: args.url.clone(),
        method,
        edge_rules,
        headers: (!headers.is_empty()).then_some(headers),
        country,
        asn,
        client_ip,
    })
}

fn parse_headers(values: &[String]) -> anyhow::Result<HashMap<String, String>> {
    anyhow::ensure!(
        values.len() <= 64,
        "at most 64 synthetic headers are supported"
    );
    let mut headers = HashMap::new();
    for header in values {
        let (name, value) = header
            .split_once(':')
            .context("expected a header of the form 'Name: value'")?;
        let name = reqwest::header::HeaderName::from_bytes(name.trim().as_bytes())
            .context("invalid HTTP header name")?;
        let value = value.trim();
        anyhow::ensure!(
            value.len() <= 8192 && reqwest::header::HeaderValue::from_str(value).is_ok(),
            "invalid value for HTTP header {name}",
        );
        anyhow::ensure!(
            headers
                .insert(name.to_string(), value.to_string())
                .is_none(),
            "duplicate HTTP header {name}",
        );
    }
    Ok(headers)
}
