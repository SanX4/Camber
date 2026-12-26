//! Camber's PC host: pairing, consent, signaling and the secure store.

pub mod dpapi;
pub mod engine;
pub mod media;
pub mod network;
pub mod server;
pub mod store;
pub mod tls;

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

pub use engine::{Boundary, Host, HostConfig, HostStatus};
pub use media::{Media, MediaCommand, MediaEvent};

/// Binds the port and runs the server, the media event loop and the once-a-second tick.
/// Returns once the port is bound, so callers can surface "port in use" immediately.
pub async fn start(host: Arc<Host>, mut media_events: mpsc::UnboundedReceiver<MediaEvent>) -> anyhow::Result<()> {
    let listener = server::bind(host.port(), host.loopback_only()).await?;
    tokio::spawn(server::serve(listener, host.clone()));
    let events = host.clone();
    tokio::spawn(async move {
        while let Some(event) = media_events.recv().await {
            events.handle_media(event).await;
        }
    });
    let ticker = host;
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        loop {
            interval.tick().await;
            ticker.tick();
        }
    });
    Ok(())
}
