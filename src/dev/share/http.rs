//! Read-only HTTP pilot. Only the origin-form path is forwarded to the dev server.
use std::{net::SocketAddr, sync::Arc, time::Duration};

use anyhow::{Result, ensure};
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{self, StatusCode, header},
    response::Response,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hyper_util::rt::TokioIo;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::{net::TcpListener, sync::Semaphore, task::JoinSet, time::timeout};

const MAX_PATH: usize = 8192;
pub(super) const MAX_BODY: usize = 4 * 1024 * 1024;
pub(super) const MAX_TYPE: usize = 256;
const MAX_ACTIVE: usize = 8;
const REQUEST_TIME: Duration = Duration::from_secs(15);

pub(super) async fn host(conn: &Connection, pid: u32, port: u16) -> Result<()> {
    let mut workers = JoinSet::new();
    loop {
        tokio::select! {
            Some(_)=workers.join_next(),if !workers.is_empty()=>{},
            pair=conn.accept_bi(),if workers.len()<MAX_ACTIVE=>{
                let (send,recv)=pair?;
                workers.spawn(async move{let _=timeout(REQUEST_TIME,serve(send,recv,pid,port)).await;});
            }
        }
    }
}

fn origin_path(value: &str) -> Result<http::uri::PathAndQuery> {
    ensure!(
        value.starts_with('/')
            && !value.starts_with("//")
            && !value.contains(['\\', '#'])
            && value.len() <= MAX_PATH,
        "invalid origin path"
    );
    Ok(value.parse()?)
}

async fn serve(mut send: SendStream, mut recv: RecvStream, pid: u32, port: u16) -> Result<()> {
    let bytes = recv.read_to_end(MAX_PATH).await?;
    let path = origin_path(std::str::from_utf8(&bytes)?)?;
    let socket = super::ownership::connect(pid, port).await?;
    let (mut client, driver) = hyper::client::conn::http1::handshake(TokioIo::new(socket)).await?;
    let request = http::Request::get(path.as_str())
        .header(header::HOST, format!("127.0.0.1:{port}"))
        .header(header::CONNECTION, "close")
        .body(Body::empty())?;
    // The local HTTP driver and upstream stream have the same cancellation lifetime.
    let response = async {
        let response = client.send_request(request).await?;
        let status = response.status();
        let mime = response
            .headers()
            .get(header::CONTENT_TYPE)
            .map_or("application/octet-stream".as_bytes(), |v| v.as_bytes())
            .to_vec();
        ensure!(
            mime.len() <= MAX_TYPE && !status.is_informational(),
            "unsupported development response"
        );
        let body = to_bytes(Body::new(response.into_body()), MAX_BODY).await?;
        Ok::<_, anyhow::Error>((status, mime, body))
    };
    tokio::pin!(response);
    let (status, mime, body) = tokio::select! {
        result=&mut response=>result?,
        result=driver=>{result?; response.await?}
    };
    send.write_all(&status.as_u16().to_be_bytes()).await?;
    send.write_all(&(mime.len() as u16).to_be_bytes()).await?;
    send.write_all(&mime).await?;
    send.write_all(&body).await?;
    send.finish()?;
    Ok(())
}

#[derive(Clone)]
pub(super) enum Source {
    Peer(Connection),
    Private(Arc<super::private::Endpoint>),
}
#[derive(Clone)]
struct Viewer {
    local: SocketAddr,
    prefix: String,
    source: Source,
    closed: tokio::sync::watch::Receiver<()>,
    permits: Arc<Semaphore>,
}
pub(super) async fn view(
    listener: TcpListener,
    source: Source,
    ready: impl FnOnce(String),
) -> Result<()> {
    // Loopback can be shared by multiple OS users. Bind a random capability to
    // this listener only. It never leaves this process over either upstream.
    let local = listener.local_addr()?;
    let prefix = format!(
        "/{}",
        URL_SAFE_NO_PAD.encode(iroh::SecretKey::generate().to_bytes())
    );
    ready(format!("http://{local}{prefix}/"));
    // Dropping the listener must also fence already accepted HTTP keep-alive connections.
    let (_lifetime, closed) = tokio::sync::watch::channel(());
    let state = Viewer {
        local,
        prefix,
        source,
        closed,
        permits: Arc::new(Semaphore::new(MAX_ACTIVE)),
    };
    axum::serve(listener, Router::new().fallback(fetch).with_state(state)).await?;
    Ok(())
}

fn allowed(request: &Request, local: SocketAddr) -> bool {
    let headers = request.headers();
    let host = local.to_string();
    matches!(*request.method(), http::Method::GET | http::Method::HEAD)
        && request.uri().authority().is_none()
        && !headers.contains_key(header::UPGRADE)
        && headers
            .get(header::HOST)
            .is_some_and(|v| v == host.as_str())
        && headers
            .get(header::ORIGIN)
            .is_none_or(|v| v == format!("http://{host}").as_str())
        && headers
            .get("sec-fetch-site")
            .is_none_or(|v| v == "none" || v == "same-origin")
}

async fn fetch(State(mut state): State<Viewer>, request: Request) -> Result<Response, StatusCode> {
    if !allowed(&request, state.local) {
        return Err(StatusCode::FORBIDDEN);
    }
    let _permit = state
        .permits
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let path = request
        .uri()
        .path_and_query()
        .ok_or(StatusCode::BAD_REQUEST)?;
    let upstream = path
        .as_str()
        .strip_prefix(&state.prefix)
        .filter(|s| s.starts_with('/'))
        .ok_or(StatusCode::FORBIDDEN)?;
    let path = origin_path(upstream).map_err(|_| StatusCode::BAD_REQUEST)?;
    let read = async {
        match &state.source {
            Source::Peer(conn) => request_remote(conn, path).await,
            Source::Private(endpoint) => endpoint.read(path).await,
        }
    };
    tokio::select! {
        biased;
        _=state.closed.changed()=>Err(StatusCode::GONE),
        result=timeout(REQUEST_TIME,read)=>result.map_err(|_|StatusCode::GATEWAY_TIMEOUT)?.map_err(|_|StatusCode::BAD_GATEWAY)
    }
}

async fn request_remote(conn: &Connection, path: http::uri::PathAndQuery) -> Result<Response> {
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(path.as_str().as_bytes()).await?;
    send.finish()?;
    let mut header = [0u8; 4];
    recv.read_exact(&mut header).await?;
    let status = StatusCode::from_u16(u16::from_be_bytes([header[0], header[1]]))?;
    let size = usize::from(u16::from_be_bytes([header[2], header[3]]));
    ensure!(
        !status.is_informational() && size <= MAX_TYPE,
        "invalid dev response"
    );
    let mut mime = vec![0u8; size];
    recv.read_exact(&mut mime).await?;
    let body = recv.read_to_end(MAX_BODY).await?;
    response(status, mime, body)
}

pub(super) fn response(status: StatusCode, mime: Vec<u8>, body: Vec<u8>) -> Result<Response> {
    ensure!(
        !status.is_informational() && mime.len() <= MAX_TYPE && body.len() <= MAX_BODY,
        "invalid preview response"
    );
    // Cookies on the loopback host span ports. Keep untrusted HTML in an opaque,
    // passive origin without scripts, forms, nested frames or network access.
    Ok(Response::builder().status(status)
        .header(header::CONTENT_TYPE,mime)
        .header(header::CACHE_CONTROL,"no-store")
        .header("referrer-policy","no-referrer")
        .header("x-content-type-options","nosniff")
        .header("content-security-policy","sandbox; default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; img-src data:; style-src 'unsafe-inline'")
        .body(Body::from(body))?)
}
