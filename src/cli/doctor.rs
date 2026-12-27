use crate::{api::client::resolve_base_url, output};
use anyhow::{Context, ensure};
use clap::Parser;
use nrz::config::ProjectConfig;
use reqwest::{Client, Url, redirect::Policy};
use std::time::{Duration, Instant};

#[derive(Parser)]
pub struct DoctorArgs {
    /// Check the Platform API and a project's Edge without creating a deployment
    #[arg(long, required = true)]
    pub network: bool,

    /// Limit checks to this Edge node (for example edge-spb-azusa)
    #[arg(long)]
    pub node: Option<String>,

    /// Select a project instead of the current directory
    #[arg(long)]
    pub project_id: Option<String>,
}

fn relay_origin(node: &str) -> anyhow::Result<Url> {
    ensure!(
        node.starts_with("edge-")
            && node.len() <= 53
            && !node.ends_with('-')
            && node
                .bytes()
                .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || v == b'-'),
        "invalid Edge node ID"
    );
    Ok(Url::parse(&format!(
        "https://nrz-relay-{node}.onreza.app/"
    ))?)
}

async fn probe(client: &Client, url: Url, relay: bool) -> serde_json::Value {
    let started = Instant::now();
    let result = client.get(url).send().await;
    let status = match result {
        Ok(response) if relay && response.status().as_u16() == 204 => "ok",
        Ok(_) if !relay => "reachable",
        Ok(_) => "unexpected_status",
        Err(e) if e.is_timeout() => "timeout",
        Err(_) => "connection_failed",
    };
    serde_json::json!({"status":status,"elapsedMs":started.elapsed().as_millis()})
}

async fn dns(origin: &Url) -> serde_json::Value {
    let started = Instant::now();
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host((origin.host_str().unwrap_or_default(), 443)),
    )
    .await;
    let status = match result {
        Ok(Ok(mut addrs)) => {
            if addrs.next().is_some() {
                "ok"
            } else {
                "failed"
            }
        }
        Err(_) => "timeout",
        _ => "failed",
    };
    serde_json::json!({"status":status,"elapsedMs":started.elapsed().as_millis()})
}

async fn project_target(
    args: &DoctorArgs,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
    json: bool,
    key: &iroh::SecretKey,
) -> anyhow::Result<Option<nrz_api::TargetResponseItem>> {
    let (api, id) =
        super::remote::project_client(token, workspace, args.project_id.as_deref(), config, json)
            .await?;
    Ok(api
        .source_network(id.parse()?, key.public().to_string(), args.node.clone())
        .await?
        .target)
}

pub async fn run(
    args: DoctorArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    use nrz_source_publisher::ingress_v2::network::{Mode, Target};
    let api = Url::parse(&resolve_base_url()).context("invalid API URL")?;
    let mut relay = args.node.as_deref().map(relay_origin).transpose()?;
    let http = Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(Policy::none())
        .build()?;
    let (api_status, dns_status) = tokio::join!(probe(&http, api.clone(), false), dns(&api));
    let configured = ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()));
    let mut report = serde_json::json!({"api":api_status,"apiDns":dns_status,
        "proxy":{"status":if configured {"configured"} else {"absent"}}});
    let key = iroh::SecretKey::generate();
    let mut target = None;
    let admission = if args.project_id.is_none() && config.project.id.is_none() {
        "no_project"
    } else {
        match tokio::time::timeout(
            Duration::from_secs(8),
            project_target(&args, token, workspace, config, json, &key),
        )
        .await
        {
            Err(_) => "timeout",
            Ok(Ok(Some(issued))) => {
                ensure!(
                    args.node.as_ref().is_none_or(|node| node == &issued.node),
                    "unexpected receiver node"
                );
                let origin = relay_origin(&issued.node)?;
                report["edge"] = serde_json::json!({"status":issued.node});
                let url = issued.relay.then(|| origin.clone().into());
                relay = issued.relay.then_some(origin);
                target = Some(Target {
                    peer: issued.receiver.parse()?,
                    direct: issued
                        .addresses
                        .iter()
                        .map(|addr| addr.parse())
                        .collect::<Result<Vec<_>, _>>()?,
                    relay: url,
                    proof: issued.proof,
                });
                "ok"
            }
            Ok(Ok(None)) => "no_receiver",
            Ok(Err(error)) => {
                match error.downcast_ref::<crate::api::client::StructuredApiError>() {
                    Some(e) if matches!(e.status.as_u16(), 401 | 403) => "denied",
                    Some(e) if e.status.as_u16() == 429 => "rate_limited",
                    _ => "unavailable",
                }
            }
        }
    };
    report["admission"] = serde_json::json!({"status":admission});
    if let Some(origin) = relay {
        let (ping, lookup) = tokio::join!(probe(&http, origin.join("ping")?, true), dns(&origin));
        report["relayHttps"] = ping;
        report["relayDns"] = lookup;
    }
    if let Some(target) = target {
        for (name, mode) in [
            ("direct", Mode::Direct),
            ("relay", Mode::Relay),
            ("auto", Mode::Auto),
        ] {
            report[name] = target.check(key.clone(), mode).await;
        }
    }
    if json {
        output::json_output(&report);
    } else {
        for (name, result) in report.as_object().into_iter().flatten() {
            let status = result["status"].as_str().unwrap_or("unknown");
            let elapsed = result["elapsedMs"]
                .as_u64()
                .map(|ms| format!("  {ms} ms"))
                .unwrap_or_default();
            let path = result["path"]
                .as_str()
                .filter(|v| *v != "unknown")
                .map(|v| format!(" via {v}"))
                .unwrap_or_default();
            eprintln!("  {name}  {status}{path}{elapsed}");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "doctor_tests.rs"]
mod tests;
