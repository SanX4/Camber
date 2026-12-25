//! The whole Windows side in one run: a software phone pairs over pinned TLS, is approved,
//! streams real H.264 over WebRTC, and the pictures must reach a reader that speaks the Camber
//! Camera shared-memory format — then stop cleanly when the PC ends the session.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::mpsc as std_mpsc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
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
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree};
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

use camber_core::{ReactionKind, SessionPhase};
use camber_host::{Host, HostConfig};
use camber_media::camera::{self, HEADER_BYTES, SHARED_BYTES, SHARED_MAGIC, SHARED_VERSION, SharedHeader};
use camber_media::h264::{Encoder, MfThread, Nv12Frame};
use camber_media::rtc::phone::FakePhone;
use camber_media::{EngineOptions, MediaEngine};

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
            Err(rustls::Error::General("pin".into()))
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

/// Plays the installed camera source: creates the restricted mapping and mutex and reads frames.
struct CameraSource {
    map: HANDLE,
    mutex: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl CameraSource {
    fn create(name: &str) -> Self {
        let sid = camera::current_user_sid().unwrap();
        let sddl = HSTRING::from(format!("O:{sid}D:P(A;;GA;;;{sid})(A;;GA;;;SY)(A;;GA;;;LS)"));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: test-owned kernel objects; the descriptor is freed after use.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, 1, &mut descriptor, None).unwrap();
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let map =
                CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&attributes), PAGE_READWRITE, 0, SHARED_BYTES as u32, &HSTRING::from(name)).unwrap();
            let mutex = CreateMutexW(Some(&attributes), false, &HSTRING::from(format!("{name}.lock"))).unwrap();
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, SHARED_BYTES);
            let header = view.Value as *mut SharedHeader;
            (*header).magic = SHARED_MAGIC;
            (*header).version = SHARED_VERSION;
            Self { map, mutex, view }
        }
    }

    fn header(&self) -> SharedHeader {
        // SAFETY: plain reads from the live view.
        unsafe {
            let h = self.view.Value as *const SharedHeader;
            SharedHeader {
                magic: (*h).magic,
                version: (*h).version,
                seq: std::ptr::read_volatile(&(*h).seq),
                enabled: std::ptr::read_volatile(&(*h).enabled),
                width: (*h).width,
                height: (*h).height,
                rotation: (*h).rotation,
                mirror: (*h).mirror,
                fill: (*h).fill,
                frame_tick: (*h).frame_tick,
                consumer_tick: (*h).consumer_tick,
                owner_proof_digest: (*h).owner_proof_digest,
            }
        }
    }

    fn mark_consumer(&self) {
        // SAFETY: writes the reader's heartbeat, as the camera source does.
        unsafe { (*(self.view.Value as *mut SharedHeader)).consumer_tick = camera::tick() };
    }

    fn bright_pixels(&self, count: usize) -> usize {
        // SAFETY: reads luma bytes inside the view.
        unsafe { std::slice::from_raw_parts((self.view.Value as *const u8).add(HEADER_BYTES), count).iter().filter(|&&v| v > 180).count() }
    }
}

impl Drop for CameraSource {
    fn drop(&mut self) {
        // SAFETY: releasing test-owned objects.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.mutex);
            let _ = CloseHandle(self.map);
        }
    }
}

type Socket = WebSocketStream<TlsStream<TcpStream>>;

async fn tls(port: u16, fingerprint: &str) -> TlsStream<TcpStream> {
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned(fingerprint.to_owned())))
        .with_no_client_auth();
    let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
    TlsConnector::from(Arc::new(config)).connect(ServerName::IpAddress(Ipv4Addr::LOCALHOST.into()), tcp).await.unwrap()
}

async fn receive(socket: &mut Socket, kind: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(10), async {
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

async fn send(socket: &mut Socket, message: Value) {
    socket.send(Message::Text(message.to_string().into())).await.unwrap();
}

async fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < Duration::from_secs(15), "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn card(index: u32) -> Nv12Frame {
    let mut frame = Nv12Frame::new(640, 480);
    for y in 150..330 {
        for x in 0..640 {
            frame.data[y * 640 + x] = if (x as u32 + index * 6) % 80 < 40 { 225 } else { 60 };
        }
    }
    frame
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn phone_video_reaches_camber_camera_and_stops_on_demand() {
    let root = std::env::temp_dir().join(format!("camber-e2e-{}", uuid::Uuid::new_v4().simple()));
    let mapping = format!("Local\\CamberE2E.{}", std::process::id());
    let source = CameraSource::create(&mapping);

    let (events, events_rx) = tokio::sync::mpsc::unbounded_channel();
    let engine = MediaEngine::start(
        EngineOptions {
            register_camera: false,
            mapping_name: Some(mapping.clone()),
            addresses: Some(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]),
            preview_size: (960, 960),
        },
        events,
    );
    assert!(camber_host::Media::available(&*engine), "{}", camber_host::Media::status(&*engine));
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    let config = HostConfig { data_dir: root.clone(), port, machine_name: "E2E PC".into(), loopback_only: true };
    let host = Host::new(config, engine.clone()).unwrap();
    camber_host::start(host.clone(), events_rx).await.unwrap();
    let fingerprint = host.identity().fingerprint.clone();

    // Pair exactly as the phone does.
    let lan = camber_host::network::local_addresses().first().map(|a| a.address).expect("a local IPv4 network");
    let qr = host.create_pairing(lan).unwrap();
    let mut stream = tls(port, &fingerprint).await;
    let body = json!({"version": 1, "secret": qr.secret, "name": "Software phone", "platform": "android"}).to_string();
    let request = format!(
        "POST /pair HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    let _ = stream.read_to_end(&mut response).await;
    let text = String::from_utf8_lossy(&response);
    let paired: Value = serde_json::from_str(text.split("\r\n\r\n").nth(1).unwrap().trim()).unwrap();
    let (id, token) = (paired["device"]["id"].as_str().unwrap().to_owned(), paired["token"].as_str().unwrap().to_owned());

    let mut request = format!("wss://127.0.0.1:{port}/session").into_client_request().unwrap();
    request.headers_mut().insert("X-Camber-Device", id.parse().unwrap());
    request.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::client_async(request, tls(port, &fingerprint).await).await.unwrap();
    let initial = receive(&mut socket, "state").await["state"]["generation"].as_i64().unwrap();
    send(
        &mut socket,
        json!({"type": "capabilities", "sessionLease": true, "enhancementControls": true, "videoQuality": true, "gestureReactions": true}),
    )
    .await;
    send(&mut socket, json!({"type": "approve", "generation": initial})).await;
    let generation = receive(&mut socket, "approved").await["state"]["generation"].as_i64().unwrap();

    // The software phone runs on its own thread, like the real camera pipeline.
    let (offer_tx, offer_rx) = std_mpsc::channel();
    let (answer_tx, answer_rx) = std_mpsc::channel::<String>();
    let (done_tx, done_rx) = std_mpsc::channel::<()>();
    let phone = std::thread::spawn(move || {
        let _mf = MfThread::enter().unwrap();
        let (mut phone, offer) = FakePhone::new(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        offer_tx.send(offer).unwrap();
        let answer = answer_rx.recv().unwrap();
        phone.accept(&answer).unwrap();
        let start = Instant::now();
        while !phone.connected() && start.elapsed() < Duration::from_secs(10) {
            phone.pump(Duration::from_millis(20)).unwrap();
        }
        assert!(phone.connected());
        let mut encoder = Encoder::new(640, 480, 30, 1_500_000).unwrap();
        let mut index = 0;
        while done_rx.try_recv().is_err() && index < 900 {
            if index % 60 == 0 {
                encoder.request_keyframe();
            }
            for unit in encoder.encode(&card(index)).unwrap() {
                let _ = phone.send(&unit, str0m::rtp::VideoOrientation::Deg270);
            }
            phone.pump(Duration::from_millis(30)).unwrap();
            index += 1;
        }
    });

    let offer = tokio::task::spawn_blocking(move || offer_rx.recv().unwrap()).await.unwrap();
    send(&mut socket, json!({"type": "offer", "sdp": offer, "generation": generation})).await;
    let answer = receive(&mut socket, "answer").await;
    assert_eq!(answer["generation"], generation);
    answer_tx.send(answer["sdp"].as_str().unwrap().to_owned()).unwrap();

    wait_for("streaming", || host.snapshot().phase == SessionPhase::Streaming).await;
    wait_for("frames in the camera buffer", || source.header().seq > 10).await;
    let header = source.header();
    assert_eq!(header.enabled, 1);
    assert_eq!((header.width, header.height, header.rotation), (640, 480, 90), "dimensions and the phone's orientation reach the camera");
    assert_ne!(header.owner_proof_digest, [0; 32], "frames carry the ownership proof");
    assert!(source.bright_pixels(640 * 480) > 20_000, "real picture content, not a neutral frame");
    assert!(camera::tick() - header.frame_tick < 1000, "frames are fresh");

    let preview = engine.preview();
    let (_, image) = preview.latest();
    let image = image.expect("the PC preview shows what apps receive");
    assert_eq!((image.width, image.height), (480, 640), "the preview is upright");

    source.mark_consumer();
    wait_for("camera in use", || preview.camera_in_use()).await;

    assert!(host.react(ReactionKind::Confetti).is_ok());
    send(&mut socket, json!({"type": "setEnhancement", "generation": generation, "mode": "lowLight"})).await;
    let confirmed = loop {
        let video = receive(&mut socket, "videoSettings").await;
        if video["applied"] == "lowLight" {
            break video;
        }
    };
    assert_eq!(confirmed["requested"], "lowLight", "the engine confirms the preset only once it is applied");

    let before = source.header().seq;
    host.stop();
    wait_for("output disabled", || source.header().enabled == 0).await;
    assert_eq!(source.header().owner_proof_digest, [0; 32], "stopping revokes the proof");
    tokio::time::sleep(Duration::from_millis(400)).await;
    let after = source.header().seq;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(source.header().seq, after, "no frame is written after stop");
    assert!(after >= before);
    assert!(preview.latest().1.is_none(), "the preview clears when sharing stops");

    let _ = done_tx.send(());
    phone.join().unwrap();
    host.shutdown();
    engine.shutdown();
    std::fs::remove_dir_all(&root).ok();
}
