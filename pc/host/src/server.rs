//! HTTPS and WebSocket endpoints of protocol v1: `GET /health`, `POST /pair` and `wss /session`.

use std::net::{Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::Router;
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::service::TowerToHyperService;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio_rustls::TlsAcceptor;

use camber_core::{MAX_MESSAGE_BYTES, PROTOCOL_VERSION};

use crate::engine::Host;

#[derive(Clone)]
struct AppState {
    host: Arc<Host>,
    socket_busy: Arc<AtomicBool>,
}

pub fn router(host: Arc<Host>) -> Router {
    let state = AppState { host, socket_busy: Arc::new(AtomicBool::new(false)) };
    Router::new()
        .route("/health", get(health))
        .route("/pair", post(pair))
        .route("/session", any(session))
        .layer(DefaultBodyLimit::max(MAX_MESSAGE_BYTES))
        .with_state(state)
}

async fn health() -> Response {
    axum::Json(json!({"product": "Camber", "version": PROTOCOL_VERSION})).into_response()
}

#[derive(Deserialize)]
struct PairRequest {
    #[serde(default, alias = "Version")]
    version: i32,
    #[serde(alias = "Secret")]
    secret: Option<String>,
    #[serde(alias = "Name")]
    name: Option<String>,
    #[serde(alias = "Platform")]
    platform: Option<String>,
}

async fn pair(State(state): State<AppState>, body: Bytes) -> Response {
    let Ok(request) = serde_json::from_slice::<PairRequest>(&body) else { return StatusCode::BAD_REQUEST.into_response() };
    let (Some(secret), Some(name), Some(platform)) = (request.secret, request.name, request.platform) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if name.trim().is_empty() || name.encode_utf16().count() > 80 || !matches!(platform.as_str(), "android" | "ios") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match state.host.pair_phone(&secret, request.version, &name, &platform) {
        Ok(Some((device, token))) => {
            axum::Json(json!({"device": device, "token": token, "version": PROTOCOL_VERSION})).into_response()
        }
        Ok(None) => StatusCode::UNAUTHORIZED.into_response(),
        Err(error) => {
            tracing::error!("pairing could not be stored: {error:#}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

async fn session(
    State(state): State<AppState>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let device = headers.get("X-Camber-Device").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let auth = headers.get("Authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
    let Some(token) = auth.strip_prefix("Bearer ") else { return StatusCode::UNAUTHORIZED.into_response() };
    if !state.host.authenticate(&device, token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(upgrade) = upgrade else { return StatusCode::BAD_REQUEST.into_response() };
    if state.socket_busy.swap(true, Ordering::AcqRel) {
        return StatusCode::CONFLICT.into_response();
    }
    let busy = state.socket_busy.clone();
    upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_failed_upgrade({
            let busy = busy.clone();
            move |_| busy.store(false, Ordering::Release)
        })
        .on_upgrade(move |socket| async move {
            run_session(state.host, device, socket).await;
            busy.store(false, Ordering::Release);
        })
}

async fn run_session(host: Arc<Host>, device: String, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let (outgoing, mut queue) = mpsc::channel::<String>(256);
    let abort = Arc::new(Notify::new());

    let writer_abort = abort.clone();
    let writer = tokio::spawn(async move {
        let mut keepalive = tokio::time::interval(Duration::from_secs(5));
        keepalive.tick().await;
        loop {
            let message = tokio::select! {
                next = queue.recv() => match next {
                    Some(text) => Message::Text(text.into()),
                    None => break,
                },
                _ = keepalive.tick() => Message::Ping(Bytes::new()),
            };
            match tokio::time::timeout(Duration::from_secs(3), sink.send(message)).await {
                Ok(Ok(())) => {}
                _ => {
                    writer_abort.notify_one();
                    break;
                }
            }
        }
        let _ = sink.close().await;
    });

    if host.phone_connected(&device, outgoing, abort.clone()).is_ok() {
        loop {
            let next = tokio::select! {
                next = stream.next() => next,
                _ = abort.notified() => break,
            };
            let text = match next {
                Some(Ok(Message::Text(text))) => text,
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                Some(Ok(Message::Close(_))) | None => break,
                Some(Ok(Message::Binary(_))) => break,
                Some(Err(error)) => {
                    let _ = error;
                    break;
                }
            };
            let Ok(message) = serde_json::from_str::<Value>(text.as_str()) else { break };
            if host.handle_phone(&device, message).await.is_err() {
                break;
            }
        }
    }
    host.phone_disconnected();
    writer.abort();
}

/// Binds the HTTPS port: dual-stack where available, otherwise IPv4.
pub async fn bind(port: u16, loopback_only: bool) -> Result<TcpListener> {
    if loopback_only {
        return Ok(TcpListener::bind(("127.0.0.1", port)).await?);
    }
    let socket = socket2::Socket::new(socket2::Domain::IPV6, socket2::Type::STREAM, Some(socket2::Protocol::TCP));
    if let Ok(socket) = socket {
        if socket.set_only_v6(false).is_ok() {
            socket.set_nonblocking(true)?;
            let address: SocketAddr = (Ipv6Addr::UNSPECIFIED, port).into();
            if socket.bind(&address.into()).is_ok() && socket.listen(128).is_ok() {
                return Ok(TcpListener::from_std(socket.into())?);
            }
        }
    }
    TcpListener::bind(("0.0.0.0", port))
        .await
        .with_context(|| format!("Port {port} is already in use. Close other copies of Camber and try again."))
}

/// Serves TLS connections until the listener fails. At most 64 connections are handled at once.
pub async fn serve(listener: TcpListener, host: Arc<Host>) -> Result<()> {
    let acceptor = TlsAcceptor::from(host.identity().server_config()?);
    let app = router(host);
    let limit = Arc::new(Semaphore::new(64));
    loop {
        let (tcp, _) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let Ok(permit) = limit.clone().try_acquire_owned() else { continue };
        let _ = tcp.set_nodelay(true);
        let acceptor = acceptor.clone();
        let service = TowerToHyperService::new(app.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let Ok(Ok(tls)) = tokio::time::timeout(Duration::from_secs(10), acceptor.accept(tcp)).await else { return };
            let builder = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
            let _ = builder.http1_only().serve_connection_with_upgrades(TokioIo::new(tls), service).await;
        });
    }
}
