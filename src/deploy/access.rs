//! Read the current Environment address and its publication and protection policies.
use std::time::Duration;

use anyhow::Context;

use crate::api::ApiClient;

async fn address(
    client: &ApiClient,
    deployment_id: &str,
    url: &str,
) -> anyhow::Result<nrz_api::Deployment200Response> {
    let deployment = client
        .approved_step(async |api| api.deployment(deployment_id).await)
        .await?;
    anyhow::ensure!(
        deployment.id.to_string() == deployment_id,
        "returned deployment ID does not match the live deployment"
    );
    anyhow::ensure!(
        deployment.is_active
            && deployment.status == nrz_api::Project200ResponseProjectLatestDeploymentStatus::Live,
        "deployment is no longer active and live"
    );
    let returned = deployment
        .url
        .as_deref()
        .context("environment address is unavailable")?;
    anyhow::ensure!(
        returned.trim_end_matches('/') == url.trim_end_matches('/'),
        "returned URL does not match the deployment environment address"
    );
    Ok(deployment)
}

// Querying a new hostname before publication can cache NXDOMAIN for minutes.
pub(super) async fn wait_for_dns(
    client: &ApiClient,
    deployment_id: &str,
    url: &str,
) -> anyhow::Result<()> {
    let mut poll = client.polling()?;
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let deployment = address(&poll(), deployment_id, url).await?;
            if deployment
                .url_dns_published
                .context("DNS publication status is unavailable")?
            {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    })
    .await
    .context("DNS publication was not confirmed within 60 seconds")?
}

pub(super) async fn read(
    client: &ApiClient,
    deployment_id: &str,
    url: &str,
) -> anyhow::Result<bool> {
    let deployment = address(client, deployment_id, url).await?;
    protection(
        deployment.is_preview,
        deployment.project.preview_protection_enabled,
    )
    .context("Preview protection is hidden. Check projects.read and its approval requirements.")
}

pub(super) fn protection(
    is_preview: bool,
    preview_protection_enabled: Option<bool>,
) -> Option<bool> {
    preview_protection_enabled.map(|enabled| is_preview && enabled)
}
