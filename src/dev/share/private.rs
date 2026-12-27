//! A protected preview handles the request under its own declared workload identity.
use super::{
    CHECK, SESSION,
    http::{self, Source},
};
use crate::api::ApiClient;
use anyhow::{Context, Result, ensure};
use axum::{
    http::{header, uri::PathAndQuery},
    response::Response,
};
use nrz_api::DevConnectRequestBody;
use std::{io::Read, net::Ipv4Addr, path::PathBuf, sync::Arc};
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};
use uuid::Uuid;

#[derive(clap::Args)]
pub struct PrivateArgs {
    #[arg(long)]
    project_id: Uuid,
    #[arg(long)]
    environment_id: Uuid,
    /// Private provider service
    #[arg(long)]
    service_id: Uuid,
    /// Private compute layer
    #[arg(long)]
    layer: String,
    /// Declared HTTP port name
    #[arg(long)]
    endpoint: String,
    /// Currently active protected preview running the authorized adapter
    #[arg(long)]
    adapter_deployment_id: Uuid,
    #[arg(long)]
    adapter_layer: String,
    /// File containing an existing short-lived preview access secret
    #[arg(long)]
    preview_secret_file: PathBuf,
    #[arg(long, default_value_t = 0)]
    local_port: u16,
}

pub(super) struct Endpoint {
    client: ApiClient,
    project: Uuid,
    scope: DevConnectRequestBody,
    origin: String,
    preview: reqwest::Client,
    credential: header::HeaderValue,
}

impl PrivateArgs {
    pub(crate) async fn view(self, client: ApiClient, json: bool) -> Result<&'static str> {
        let mut secret = String::new();
        std::fs::File::open(self.preview_secret_file)?
            .take(515)
            .read_to_string(&mut secret)?;
        ensure!(
            secret.len() < 515 && (1..=512).contains(&secret.trim().len()),
            "invalid preview credential"
        );
        let mut credential = header::HeaderValue::from_str(secret.trim())?;
        credential.set_sensitive(true);
        let mut scope = DevConnectRequestBody {
            environment_id: self.environment_id,
            adapter_deployment_id: self.adapter_deployment_id,
            service_id: self.service_id,
            layer_name: self.layer,
            adapter_layer_name: self.adapter_layer,
            port_name: self.endpoint,
            path: None,
            binding: None,
        };
        let project = self.project_id;
        let reply = timeout(CHECK, client.dev_connect(project, scope.clone())).await??;
        let origin = reply.origin;
        let url = reqwest::Url::parse(&origin)?;
        ensure!(
            url.scheme() == "https" && url.origin().ascii_serialization() == origin,
            "invalid adapter origin"
        );
        scope.binding = Some(reply.binding);
        let preview = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let endpoint = Arc::new(Endpoint {
            client,
            project,
            scope,
            origin,
            preview,
            credential,
        });
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, self.local_port)).await?;
        tokio::select! {
            result=endpoint.monitor()=>result,
            result=http::view(listener,Source::Private(endpoint.clone()),|url|super::announce(url,json,"private test endpoint"))=>result.map(|()|"closed"),
            _=tokio::signal::ctrl_c()=>Ok("interrupted"),
            _=sleep(SESSION)=>Ok("expired"),
        }
    }
}

impl Endpoint {
    async fn monitor(&self) -> Result<&'static str> {
        loop {
            sleep(CHECK).await;
            self.authorize(None).await?;
        }
    }
    async fn authorize(&self, path: Option<String>) -> Result<Option<Uuid>> {
        let mut scope = self.scope.clone();
        scope.path = path;
        let reply = timeout(CHECK, self.client.dev_connect(self.project, scope)).await??;
        ensure!(
            reply.origin == self.origin && Some(&reply.binding) == self.scope.binding.as_ref(),
            "private endpoint changed"
        );
        Ok(reply.proof)
    }
    pub(super) async fn read(&self, path: PathAndQuery) -> Result<Response> {
        let proof = self
            .authorize(Some(path.to_string()))
            .await?
            .context("missing private read proof")?;
        let mut reply = self
            .preview
            .post(format!("{}/_nrz/read", self.origin))
            .header("x-onreza-protection-bypass", self.credential.clone())
            .json(&serde_json::json!({"proof":proof,"path":path.as_str()}))
            .send()
            .await?;
        ensure!(
            reply.headers().get("x-dev-read").is_some_and(|v| v == "1"),
            "private adapter refused access"
        );
        let status = reply.status();
        let mime = reply
            .headers()
            .get(header::CONTENT_TYPE)
            .map_or("application/octet-stream".as_bytes(), |v| v.as_bytes())
            .to_vec();
        let mut body = Vec::new();
        while let Some(chunk) = reply.chunk().await? {
            ensure!(
                chunk.len() <= http::MAX_BODY - body.len(),
                "private response too large"
            );
            body.extend_from_slice(&chunk);
        }
        http::response(status, mime, body)
    }
}

#[cfg(test)]
#[path = "private_tests.rs"]
mod private_tests;
