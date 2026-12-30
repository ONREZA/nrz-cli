use anyhow::{Context, bail};
use nrz_api::DomainResponseItem as Domain;

use crate::api::ApiClient;
use crate::execution_context;
use crate::output;
use nrz::config::ProjectConfig;

use super::domains::{DomainsArgs, DomainsCommand};

pub async fn run(
    args: DomainsArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    if let DomainsCommand::AddressChanges = args.command {
        let client = ApiClient::authenticated(&crate::auth::resolve_token(token, workspace)?)?;
        let response = client.domain_address_changes().await?;
        if json {
            output::json_output(&response);
        } else {
            eprintln!("DNS changes requiring action: {}", response.remaining);
            for item in &response.changes {
                eprintln!("{}", address_change(item));
            }
        }
        return Ok(());
    }
    if let DomainsCommand::Zones {
        search,
        cursor,
        limit,
    } = &args.command
    {
        let client = ApiClient::authenticated(&crate::auth::resolve_token(token, workspace)?)?;
        let response = client
            .domain_zones(search.clone(), cursor.clone(), *limit)
            .await?;
        if json {
            output::json_output(&response);
        } else {
            for zone in &response.domains {
                eprintln!("{}  {}", zone.id, output::terminal_line(&zone.zone_name));
            }
            if let Some(cursor) = response.next {
                eprintln!("Next page: --cursor {}", output::terminal_line(&cursor));
            }
        }
        return Ok(());
    }
    let client =
        crate::auth::connect_workflow(token, workspace, json, output::Phase::Domains).await?;
    let project_id = nrz::config::resolve_project_id(args.project_id.as_deref(), config)?;

    match args.command {
        DomainsCommand::Zones { .. } | DomainsCommand::AddressChanges => unreachable!(),
        DomainsCommand::List => list(&client, &project_id, json).await,
        DomainsCommand::Add {
            domain,
            service_id,
            environment,
            redirect_from_www,
        } => {
            add(
                &client,
                &project_id,
                &domain,
                service_id.as_deref(),
                environment.as_deref(),
                redirect_from_www,
                json,
            )
            .await
        }
        DomainsCommand::Remove { domain_id } => {
            remove(&client, &project_id, &domain_id, json).await
        }
        DomainsCommand::Verify { domain_id } => {
            verify(&client, &project_id, &domain_id, json).await
        }
    }
}

fn address_change(item: &nrz_api::AddressChange200ResponseChange) -> String {
    use nrz_api::AddressChange200ResponseChangeStatus::Managed;
    use output::terminal_line;

    let mut lines = vec![format!(
        "{}  {}  deadline {}  DNS ready={}  HTTPS ready={}",
        terminal_line(&item.hostname),
        item.status,
        item.deadline.to_rfc3339(),
        item.dns_ready,
        item.https_ready
    )];
    if item.action_required {
        lines.push("  Action required. Check the records at your DNS provider.".into());
        for value in item.retiring_aliases.iter().chain(&item.retiring_addresses) {
            lines.push(format!("  Retiring: {}", terminal_line(value)));
        }
        if matches!(item.status, Managed) {
            lines.push("  Edit the custom record in the managed zone to point to its intended service, or remove it if unused.".into());
        } else {
            if let Some(name) = &item.target_cname {
                let kind = match item.apex {
                    Some(true) => "ALIAS / ANAME",
                    Some(false) => "CNAME",
                    None => "CNAME for a subdomain or ALIAS / ANAME at the zone apex",
                };
                lines.push(format!("  Use {kind} {}", terminal_line(name)));
            }
            if item.target_addresses.is_empty() {
                if item.target_cname.is_none() {
                    lines.push("  Replacement pending. Check again later.".into());
                }
            } else {
                lines
                    .push("  For IP records instead, replace the full A and AAAA set with:".into());
                for ip in &item.target_addresses {
                    let kind = if ip.contains(':') { "AAAA" } else { "A" };
                    lines.push(format!("    {kind} {}", terminal_line(ip)));
                }
            }
        }
    }
    lines.join("\n")
}

async fn list(client: &ApiClient, project_id: &str, json: bool) -> anyhow::Result<()> {
    let resp = client
        .approved_step(async |api| api.project_domains(project_id).await)
        .await
        .context("failed to fetch domains")?;

    if json {
        output::json_output(&resp);
    } else if resp.domains.is_empty() {
        eprintln!("  No custom domains found.");
        return Ok(());
    } else {
        eprintln!();
        eprintln!(
            "  {:<40} {:<12} {:<10} {}",
            console::style("Domain").bold(),
            console::style("DNS").bold(),
            console::style("TLS").bold(),
            console::style("Environment").bold(),
        );
        eprintln!("  {}", "-".repeat(75));

        for d in &resp.domains {
            let dns = format_status(&output::terminal_line(&d.dns_status.to_string()));
            let tls = format_status(&output::terminal_line(&d.tls_status.to_string()));
            let domain = output::terminal_line(&d.domain);
            let env_name = output::terminal_line(&d.environment.name);
            eprintln!("  {domain:<40} {dns:<12} {tls:<10} {env_name}");
        }
        eprintln!();
    }

    Ok(())
}

fn format_status(status: &str) -> String {
    match status.to_uppercase().as_str() {
        "VALIDATED" | "ISSUED" => console::style(status.to_lowercase()).green().to_string(),
        "PENDING" => console::style(status.to_lowercase()).yellow().to_string(),
        "FAILED" => console::style(status.to_lowercase()).red().to_string(),
        _ => status.to_lowercase(),
    }
}

async fn add(
    client: &ApiClient,
    project_id: &str,
    domain: &str,
    service_id: Option<&str>,
    environment: Option<&str>,
    redirect_from_www: bool,
    json: bool,
) -> anyhow::Result<()> {
    let project_dir = std::path::Path::new(".");
    let context = if redirect_from_www {
        execution_context::resolve_for_selected_service(
            client,
            project_id,
            project_dir,
            environment,
            service_id,
        )
        .await?
    } else {
        execution_context::resolve_for_service_mutation(
            client,
            project_id,
            project_dir,
            environment,
            None,
            service_id,
        )
        .await?
    };
    let env_id = context.product_environment_id;

    let (zone_id, label) = connected_zone(client, domain).await?;
    validate_www_redirect(&label, redirect_from_www)?;
    let body = nrz_api::HostnameRequestBody {
        additional_properties: Default::default(),
        name: label,
        project_id: project_id.parse().context("invalid project ID")?,
        service_id: Some(context.service_id.parse().context("invalid Service ID")?),
        environment_id: env_id.parse().context("invalid environment ID")?,
        redirect_from_www: Some(redirect_from_www),
        replace_record_ids: None,
    };
    let resp = client
        .approved_step(async |api| api.attach_hostname(zone_id, body.clone()).await)
        .await
        .context("failed to add domain")?;

    let redirect_from_www = resp.hostname.redirect_from_www.unwrap_or(redirect_from_www);
    if json {
        output::json_output(&serde_json::json!({
            "id": resp.hostname.id,
            "domain": resp.hostname.domain,
            "dnsMode": resp.hostname.dns_mode,
            "redirectFromWww": redirect_from_www,
        }));
    } else {
        output::success(
            false,
            format!(
                "Added domain {}{}",
                console::style(&resp.hostname.domain).bold(),
                if redirect_from_www {
                    " with www redirect"
                } else {
                    ""
                },
            ),
            output::Phase::Domains,
        );
    }

    Ok(())
}

async fn remove(
    client: &ApiClient,
    project_id: &str,
    domain_id: &str,
    json: bool,
) -> anyhow::Result<()> {
    let domain = find_project_domain(client, project_id, domain_id).await?;
    if let Some(zone) = domain.managed_dns_zone.as_ref() {
        client
            .approved_step(async |api| api.detach_hostname(zone.id, domain.id).await)
            .await
            .context("failed to remove domain")?;
    } else if domain.dns_mode == nrz_api::DomainResponseItemDnsMode::PlatformSubdomain {
        client
            .approved_step(async |api| api.delete_platform_subdomain(project_id, domain.id).await)
            .await
            .context("failed to remove platform subdomain")?;
    } else {
        bail!("domain is not attached to a workspace zone; reconnect it before removal");
    }

    if json {
        output::json_output(&serde_json::json!({
            "id": domain_id,
            "status": "deleted",
        }));
    } else {
        output::success(false, "Domain removed.", output::Phase::Domains);
    }

    Ok(())
}

async fn verify(
    client: &ApiClient,
    project_id: &str,
    domain_id: &str,
    json: bool,
) -> anyhow::Result<()> {
    let domain = find_project_domain(client, project_id, domain_id).await?;
    let zone_id = domain
        .managed_dns_zone
        .as_ref()
        .map(|zone| zone.id)
        .ok_or_else(|| anyhow::anyhow!("domain is not attached to a workspace domain"))?;

    let resp = client
        .approved_step(async |api| api.verify_domain_zone(zone_id).await)
        .await
        .context("failed to verify domain")?;

    if json {
        output::json_output(&serde_json::json!({
            "id": domain.id,
            "domain": domain.domain,
            "zoneId": zone_id,
            "requeued": resp.requeued,
            "delegation": resp.delegation,
        }));
    } else if resp
        .delegation
        .as_ref()
        .is_some_and(|status| status.delegated)
    {
        output::success(false, "Domain delegation verified.", output::Phase::Domains);
    } else {
        output::warn(
            false,
            "Domain verification queued. Check your DNS records.",
            output::Phase::Domains,
        );
    }

    Ok(())
}

async fn find_project_domain(
    client: &ApiClient,
    project_id: &str,
    domain_id: &str,
) -> anyhow::Result<Domain> {
    let binding_id: uuid::Uuid = domain_id.parse().context("invalid domain binding ID")?;
    client
        .approved_step(async |api| api.project_domains(project_id).await)
        .await
        .context("failed to fetch domains")?
        .domains
        .into_iter()
        .find(|domain| domain.id == binding_id)
        .ok_or_else(|| anyhow::anyhow!("domain not found in project: {domain_id}"))
}

fn ascii_hostname(domain: &str) -> anyhow::Result<String> {
    let domain = domain.strip_suffix('.').unwrap_or(domain);
    let url::Host::Domain(domain) = url::Host::parse(domain).context("invalid domain name")? else {
        bail!("a domain name is required, not an IP address");
    };
    Ok(domain)
}

// Every registrable candidate ends in the same two labels. Retain only
// the most specific match across pages, regardless of the listing order.
async fn connected_zone(client: &ApiClient, domain: &str) -> anyhow::Result<(uuid::Uuid, String)> {
    let domain = ascii_hostname(domain)?;
    let start = domain
        .rmatch_indices('.')
        .nth(1)
        .map_or(0, |(index, _)| index + 1);
    let mut cursor = None;
    let mut best = None;
    let mut poll = client.polling()?;
    loop {
        let page = poll()
            .approved_step(async |api| {
                api.domain_zones(Some(domain[start..].to_string()), cursor.clone(), 200)
                    .await
            })
            .await
            .context("failed to list connected domain zones")?;
        best = matching_zone(&domain, page.domains.iter().chain(&best)).cloned();
        let Some(next) = page.next else {
            break;
        };
        if cursor.as_ref().is_some_and(|last| last >= &next) {
            bail!("DNS zone cursor did not advance");
        }
        cursor = Some(next);
    }
    hostname_zone(&domain, best.as_slice())
}

fn matching_zone<'a>(
    domain: &str,
    zones: impl Iterator<Item = &'a nrz_api::Domain200ResponseDomain>,
) -> Option<&'a nrz_api::Domain200ResponseDomain> {
    zones
        .filter(|zone| {
            domain == zone.zone_name
                || domain
                    .strip_suffix(&zone.zone_name)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
        .max_by_key(|zone| zone.zone_name.len())
}

/// Resolve an FQDN to the most specific connected zone and a relative DNS label.
pub(crate) fn hostname_zone(
    domain: &str,
    zones: &[nrz_api::Domain200ResponseDomain],
) -> anyhow::Result<(uuid::Uuid, String)> {
    let domain = ascii_hostname(domain)?;
    let zone = matching_zone(&domain, zones.iter())
        .context("no connected workspace zone matches this hostname; connect the domain first")?;
    let label = if domain == zone.zone_name {
        "@".to_string()
    } else {
        domain[..domain.len() - zone.zone_name.len() - 1].to_string()
    };
    Ok((zone.id, label))
}

pub(crate) fn validate_www_redirect(label: &str, redirect_from_www: bool) -> anyhow::Result<()> {
    if redirect_from_www && label != "@" {
        return Err(output::coded_error(
            "DOMAIN_WWW_REDIRECT_REQUIRES_APEX",
            "--redirect-from-www requires the apex hostname of a connected workspace zone",
        ));
    }
    Ok(())
}
