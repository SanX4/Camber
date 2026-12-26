//! Real-server checks over pinned TLS and WebSocket, ported from the previous integration suite.
//! Each test runs its own host on a free port with an isolated data folder and a fake video engine.

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

use camber_core::{CameraFacing, EnhancementMode, ReactionKind, VisualSettings};
use camber_host::{Host, HostConfig, Media, MediaCommand, MediaEvent};

struct FakeMedia {
    available: bool,
    commands: Mutex<Vec<MediaCommand>>,
}

impl Media for FakeMedia {
    fn available(&self) -> bool {
        self.available
    }
    fn status(&self) -> String {
        "The video engine is unavailable on this PC.".into()
    }
    fn send(&self, command: MediaCommand) {
        self.commands.lock().push(command);
    }
}

#[derive(Debug)]
struct Pinned(String);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if hex::encode_upper(Sha256::digest(end.as_ref())) == self.0 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("fingerprint mismatch".into()))
        }
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

struct Harness {
    host: Arc<Host>,
    media: Arc<FakeMedia>,
    events: tokio::sync::mpsc::UnboundedSender<MediaEvent>,
    port: u16,
    address: Ipv4Addr,
    fingerprint: String,
    root: std::path::PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port()
}

async fn harness(media_available: bool) -> Harness {
    let root = std::env::temp_dir().join(format!("camber-it-{}", uuid::Uuid::new_v4().simple()));
    let port = free_port();
    let media = Arc::new(FakeMedia { available: media_available, commands: Mutex::new(Vec::new()) });
    let config = HostConfig { data_dir: root.clone(), port, machine_name: "Test PC".into(), loopback_only: true };
    let host = Host::new(config, media.clone()).unwrap();
    let (events, receiver) = tokio::sync::mpsc::unbounded_channel();
    camber_host::start(host.clone(), receiver).await.unwrap();
    let address = camber_host::network::local_addresses().first().map(|a| a.address).expect("a local IPv4 network is required");
    let fingerprint = host.identity().fingerprint.clone();
    Harness { host, media, events, port, address, fingerprint, root }
}

async fn tls(h: &Harness, fingerprint: &str) -> std::io::Result<TlsStream<TcpStream>> {
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned(fingerprint.to_owned())))
        .with_no_client_auth();
    let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, h.port)).await?;
    TlsConnector::from(Arc::new(config)).connect(ServerName::IpAddress(Ipv4Addr::LOCALHOST.into()), tcp).await
}

async fn http(h: &Harness, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let mut stream = tls(h, &h.fingerprint).await.unwrap();
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        h.port,
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    let _ = stream.read_to_end(&mut response).await;
    let text = String::from_utf8_lossy(&response);
    let status = text.split_whitespace().nth(1).unwrap().parse().unwrap();
    let json = text.split("\r\n\r\n").nth(1).and_then(|b| serde_json::from_str(b.trim()).ok()).unwrap_or(Value::Null);
    (status, json)
}

type Socket = WebSocketStream<TlsStream<TcpStream>>;

async fn connect(h: &Harness, id: &str, token: &str) -> Result<Socket, tokio_tungstenite::tungstenite::Error> {
    let stream = tls(h, &h.fingerprint).await.unwrap();
    let mut request = format!("wss://127.0.0.1:{}/session", h.port).into_client_request().unwrap();
    request.headers_mut().insert("X-Camber-Device", id.parse().unwrap());
    request.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
    tokio_tungstenite::client_async(request, stream).await.map(|(socket, _)| socket)
}

async fn send(socket: &mut Socket, message: Value) {
    socket.send(Message::Text(message.to_string().into())).await.unwrap();
}

async fn receive(socket: &mut Socket, kind: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Text(text))) => {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["type"] == kind {
                        return value;
                    }
                }
                Some(Ok(_)) => continue,
                other => panic!("socket ended while waiting for {kind}: {other:?}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {kind}"))
}

async fn enroll(h: &Harness) -> (String, String) {
    let qr = h.host.create_pairing(h.address).unwrap();
    let (status, body) =
        http(h, "POST", "/pair", Some(json!({"version": 1, "secret": qr.secret, "name": "Camber integration test", "platform": "android"}))).await;
    assert_eq!(status, 200);
    (body["device"]["id"].as_str().unwrap().to_owned(), body["token"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn pinned_tls_pairing_and_replay() {
    let h = harness(true).await;
    let (status, health) = http(&h, "GET", "/health", None).await;
    assert_eq!(status, 200, "pinned TLS reaches real server");
    assert_eq!(health, json!({"product": "Camber", "version": 1}));

    assert!(tls(&h, &"0".repeat(64)).await.is_err(), "wrong PC certificate is rejected without insecure fallback");

    let qr = h.host.create_pairing(h.address).unwrap();
    assert_eq!(qr.endpoint, format!("https://{}:{}", h.address, h.port));
    assert_eq!(qr.fingerprint, h.fingerprint);
    let body = json!({"version": 1, "secret": qr.secret, "name": "Camber integration test", "platform": "android"});
    let wrong = json!({"version": 1, "secret": "0".repeat(64), "name": "Camber integration test", "platform": "android"});
    assert_eq!(http(&h, "POST", "/pair", Some(wrong)).await.0, 401, "wrong pairing secret is rejected");
    let (status, enrolled) = http(&h, "POST", "/pair", Some(body.clone())).await;
    assert_eq!(status, 200, "valid single-use pairing succeeds");
    assert_eq!(enrolled["version"], 1);
    assert_eq!(enrolled["device"]["platform"], "android");
    assert_eq!(enrolled["token"].as_str().unwrap().len(), 64);
    assert_eq!(http(&h, "POST", "/pair", Some(body)).await.0, 401, "pairing replay is rejected by real server");

    let bad_platform = json!({"version": 1, "secret": "0".repeat(64), "name": "x", "platform": "symbian"});
    assert_eq!(http(&h, "POST", "/pair", Some(bad_platform)).await.0, 400);
    let long_name = json!({"version": 1, "secret": "0".repeat(64), "name": "x".repeat(81), "platform": "android"});
    assert_eq!(http(&h, "POST", "/pair", Some(long_name)).await.0, 400);
    assert_eq!(http(&h, "POST", "/pair", None).await.0, 400);
    assert!(h.host.create_pairing(Ipv4Addr::LOCALHOST).is_err(), "loopback is never offered to phones");
}

#[tokio::test]
async fn session_authentication_and_single_socket() {
    let h = harness(true).await;
    let (id, token) = enroll(&h).await;
    assert!(connect(&h, &id, &"0".repeat(64)).await.is_err(), "wrong token is rejected");
    assert!(connect(&h, "unknown", &token).await.is_err(), "unknown device is rejected");
    let (status, _) = http(&h, "GET", "/session", None).await;
    assert_eq!(status, 401, "missing credentials are rejected before upgrade");
    let mut first = connect(&h, &id, &token).await.expect("paired phone connects");
    let state = receive(&mut first, "state").await;
    assert_eq!(state["state"]["approved"], false, "remembered pairing does not authorize video");
    assert_eq!(state["state"]["phase"], "awaitingApproval");
    receive(&mut first, "effects").await;
    match connect(&h, &id, &token).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => assert_eq!(response.status(), 409),
        other => panic!("second socket must be refused with 409, got {other:?}"),
    }
    h.host.revoke(&id).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async { while let Some(Ok(_)) = first.next().await {} })
        .await
        .expect("revoking the pairing closes the live socket");
    assert!(connect(&h, &id, &token).await.is_err(), "revoked phone can no longer connect");
}

#[tokio::test]
async fn missing_video_engine_fails_closed() {
    let h = harness(false).await;
    let (id, token) = enroll(&h).await;
    let mut socket = connect(&h, &id, &token).await.unwrap();
    let state = receive(&mut socket, "state").await;
    let generation = state["state"]["generation"].as_i64().unwrap();
    send(&mut socket, json!({"type": "capabilities", "sessionLease": true, "enhancementControls": true, "videoQuality": true})).await;
    assert!(h.host.react(ReactionKind::Hearts).is_err(), "reactions cannot run without camera approval");
    send(&mut socket, json!({"type": "approve", "generation": generation})).await;
    let error = receive(&mut socket, "error").await;
    assert!(error["message"].as_str().unwrap().contains("unavailable"), "missing native engine fails closed");
    assert!(!h.host.snapshot().approved, "unavailable video is never shown as authorized");
}

#[tokio::test]
async fn consent_configuration_presets_and_stop() {
    let h = harness(true).await;
    let (id, token) = enroll(&h).await;
    let mut socket = connect(&h, &id, &token).await.unwrap();
    let state = receive(&mut socket, "state").await;
    let initial = state["state"]["generation"].as_i64().unwrap();

    send(&mut socket, json!({"type": "approve", "generation": initial})).await;
    let error = receive(&mut socket, "error").await;
    assert!(error["message"].as_str().unwrap().contains("Update the phone app"), "Start requires a session lease");

    send(
        &mut socket,
        json!({"type": "capabilities", "sessionLease": true, "enhancementControls": true, "videoQuality": true, "gestureReactions": true}),
    )
    .await;
    send(&mut socket, json!({"type": "approve", "generation": initial})).await;
    let approved = receive(&mut socket, "approved").await;
    let generation = approved["state"]["generation"].as_i64().unwrap();
    assert!(h.media.commands.lock().contains(&MediaCommand::Permit { generation }), "consent reaches the video engine");
    let original = approved["state"]["configuration"]["camera"].as_str().unwrap().to_owned();
    let desired = if original == "front" { "back" } else { "front" };

    send(&mut socket, json!({"type": "selectCamera", "camera": desired, "generation": generation})).await;
    let command = receive(&mut socket, "configure").await["command"].clone();
    assert_eq!(command["type"], "configure");
    assert_eq!(
        serde_json::to_value(h.host.snapshot().configuration.camera).unwrap(),
        original,
        "phone lens request waits for hardware acknowledgment"
    );
    send(&mut socket, json!({"type": "ack", "ack": {"id": command["id"], "ok": true, "generation": generation, "applied": command["payload"]}}))
        .await;
    send(&mut socket, json!({"type": "ping"})).await;
    receive(&mut socket, "pong").await;
    let expected = if desired == "front" { CameraFacing::Front } else { CameraFacing::Back };
    assert_eq!(h.host.snapshot().configuration.camera, expected, "acknowledged phone camera selection reaches Windows");

    send(&mut socket, json!({"type": "offer", "sdp": "v=0", "generation": generation})).await;
    send(&mut socket, json!({"type": "offer", "sdp": "stale", "generation": generation - 1})).await;
    send(&mut socket, json!({"type": "ping"})).await;
    receive(&mut socket, "pong").await;
    let offers: Vec<_> = h.media.commands.lock().iter().filter(|c| matches!(c, MediaCommand::Offer { .. })).cloned().collect();
    assert_eq!(offers, vec![MediaCommand::Offer { sdp: "v=0".into(), generation }], "only current-generation offers reach media");

    h.events.send(MediaEvent::Answer { sdp: "answer".into(), generation }).unwrap();
    let answer = receive(&mut socket, "answer").await;
    assert_eq!(answer["sdp"], "answer");
    h.events
        .send(MediaEvent::Candidate {
            candidate: "candidate:1 1 udp 1 10.0.0.1 5000 typ host".into(),
            sdp_mid: "0".into(),
            sdp_mline_index: 0,
            generation,
        })
        .unwrap();
    let candidate = receive(&mut socket, "candidate").await;
    assert_eq!(candidate["sdpMid"], "0");
    assert_eq!(candidate["sdpMLineIndex"], 0);
    h.events.send(MediaEvent::Frame { generation }).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.host.snapshot().phase, camber_core::SessionPhase::Streaming);

    assert!(h.host.react(ReactionKind::Hearts).is_ok(), "approved current session accepts a reaction");
    assert!(h.host.react(ReactionKind::Fireworks).is_err(), "real host rate-limits overlapping reactions");

    let request_id = uuid::Uuid::new_v4().simple().to_string();
    send(&mut socket, json!({"type": "reaction", "reaction": "confetti", "generation": generation, "id": request_id})).await;
    let result = receive(&mut socket, "reactionResult").await;
    assert_eq!(result["accepted"], false, "phone reactions share the cooldown");

    send(&mut socket, json!({"type": "setEnhancement", "generation": generation, "mode": "natural"})).await;
    let video = loop {
        let video = receive(&mut socket, "videoSettings").await;
        if video["requested"] == "natural" {
            break video;
        }
    };
    assert_eq!(video["applied"], "original", "a preset is not shown as applied before the engine confirms");
    assert_eq!(h.host.status().visuals.enhancement, EnhancementMode::Natural, "phone preset reaches authoritative Windows preferences");

    let enhance = h.media.commands.lock().iter().rev().find_map(|c| match c {
        MediaCommand::Enhance { id, generation, mode } => Some((id.clone(), *generation, *mode)),
        _ => None,
    });
    let (enhance_id, enhance_generation, mode) = enhance.expect("preset reaches media");
    assert_eq!(mode, EnhancementMode::Natural);
    h.events
        .send(MediaEvent::EnhancementState(
            json!({"generation": enhance_generation, "id": enhance_id, "requested": 1, "applied": 1, "reason": "Applied", "processingMs": 1.0}),
        ))
        .unwrap();
    let confirmed = loop {
        let video = receive(&mut socket, "videoSettings").await;
        if video["applied"] == "natural" {
            break video;
        }
    };
    assert_eq!(confirmed["reason"], "Applied", "engine confirmation reaches the phone");

    h.host.set_visuals(VisualSettings { reduced_motion: true, ..VisualSettings::default() }).await.unwrap();
    assert_eq!(h.host.status().visuals.enhancement, EnhancementMode::Natural, "visual update preserves separately selected preset");
    assert!(h.host.status().visuals.reduced_motion);

    h.host.set_enhancement(EnhancementMode::LowLight).await.unwrap();
    loop {
        let video = receive(&mut socket, "videoSettings").await;
        if video["requested"] == "lowLight" {
            assert_eq!(video["applied"], "original", "Windows preset synchronizes to phone without authorizing capture");
            break;
        }
    }

    h.host.stop();
    assert!(h.host.snapshot().privacy_blocked, "PC Stop blocks live output");
    assert_eq!(receive(&mut socket, "stop").await["reason"], "stoppedOnPc", "the phone learns who stopped sharing");
    assert!(h.media.commands.lock().iter().any(|c| matches!(c, MediaCommand::Stop { .. })), "Stop reaches media");
    send(&mut socket, json!({"type": "approve", "generation": initial})).await;
    receive(&mut socket, "error").await;
    assert!(!h.host.snapshot().approved, "delayed Start from before PC Stop is rejected");
    assert!(h.host.react(ReactionKind::Hearts).is_err(), "Stop blocks late reactions as well as video");

    let current = h.host.snapshot().generation;
    send(&mut socket, json!({"type": "approve", "generation": current})).await;
    receive(&mut socket, "approved").await;
    assert!(h.host.snapshot().is_live(), "a fresh Start after Stop is accepted");
}

#[tokio::test]
async fn silent_phone_expires_consent() {
    let h = harness(true).await;
    let (id, token) = enroll(&h).await;
    let mut socket = connect(&h, &id, &token).await.unwrap();
    let generation = receive(&mut socket, "state").await["state"]["generation"].as_i64().unwrap();
    send(&mut socket, json!({"type": "capabilities", "sessionLease": true})).await;
    send(&mut socket, json!({"type": "approve", "generation": generation})).await;
    receive(&mut socket, "approved").await;
    let mut blocked = false;
    for _ in 0..90 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if h.host.snapshot().privacy_blocked {
            blocked = true;
            break;
        }
    }
    assert!(blocked, "missing phone heartbeat expires camera consent");
}

#[tokio::test]
async fn closing_the_socket_revokes_live_consent() {
    let h = harness(true).await;
    let (id, token) = enroll(&h).await;
    let mut socket = connect(&h, &id, &token).await.unwrap();
    let generation = receive(&mut socket, "state").await["state"]["generation"].as_i64().unwrap();
    send(&mut socket, json!({"type": "capabilities", "sessionLease": true})).await;
    send(&mut socket, json!({"type": "approve", "generation": generation})).await;
    receive(&mut socket, "approved").await;
    socket.close(None).await.unwrap();
    for _ in 0..50 {
        if !h.host.snapshot().approved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!h.host.snapshot().approved, "a closed connection revokes consent");
    assert!(h.host.status().connected_device.is_none());
}

#[tokio::test]
async fn malformed_and_oversized_messages_close_the_session() {
    let h = harness(true).await;
    let (id, token) = enroll(&h).await;
    let mut socket = connect(&h, &id, &token).await.unwrap();
    receive(&mut socket, "state").await;
    send(&mut socket, json!({"type": "unknownThing"})).await;
    let error = receive(&mut socket, "error").await;
    assert!(error["message"].as_str().unwrap().contains("Unsupported"));
    socket.send(Message::Text("not json".into())).await.unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return true,
                _ => continue,
            }
        }
    })
    .await
    .unwrap();
    assert!(ended, "malformed JSON ends the session");

    let mut socket = connect(&h, &id, &token).await.unwrap();
    receive(&mut socket, "state").await;
    let huge = "x".repeat(70_000);
    let _ = socket.send(Message::Text(huge.into())).await;
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return true,
                _ => continue,
            }
        }
    })
    .await
    .unwrap();
    assert!(ended, "oversized messages end the session");
}
