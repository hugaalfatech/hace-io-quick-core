//! Quinn-based QUIC transport baseline for Comet Phase-2.
//!
//! This module is transport-only:
//! - receives binary RAC frame bytes
//! - forwards bytes to a processor
//! - writes processor output bytes back to the same bi-stream
//!
//! It does NOT verify ASTC/APA nor execute RC logic.

use std::error::Error;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use quick_core::{Connecting, Endpoint, RecvStream, SendStream, ServerConfig, TransportConfig, VarInt};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

#[derive(Debug, Clone, Copy)]
pub struct QuicServerLimits {
    pub max_bidi_streams: u32,
    pub stream_receive_window: u64,
    pub receive_window: u64,
    pub keep_alive_ms: u64,
}

impl Default for QuicServerLimits {
    fn default() -> Self {
        Self {
            max_bidi_streams: 1_000_000,
            stream_receive_window: 32 * 1024 * 1024,
            receive_window: 64 * 1024 * 1024,
            keep_alive_ms: 2_000,
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuicServerOptions {
    pub bind_addr: SocketAddr,
    pub server_names: Vec<String>,
    pub max_frame_bytes: usize,
    pub limits: QuicServerLimits,
}

impl Default for QuicServerOptions {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 3618),
            server_names: vec!["localhost".to_string()],
            max_frame_bytes: 64 * 1024,
            limits: QuicServerLimits::default(),
        }
    }
}

#[derive(Debug)]
pub enum QuicStackError {
    ServerConfig(String),
    Endpoint(String),
    Accept(String),
    Io(String),
    Processor(String),
    FrameTooLarge { max: usize },
}

impl fmt::Display for QuicStackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QuicStackError::ServerConfig(msg) => write!(f, "server config error: {msg}"),
            QuicStackError::Endpoint(msg) => write!(f, "endpoint error: {msg}"),
            QuicStackError::Accept(msg) => write!(f, "accept error: {msg}"),
            QuicStackError::Io(msg) => write!(f, "io error: {msg}"),
            QuicStackError::Processor(msg) => write!(f, "processor error: {msg}"),
            QuicStackError::FrameTooLarge { max } => {
                write!(f, "frame exceeds max bytes ({max})")
            }
        }
    }
}

impl Error for QuicStackError {}

pub type Result<T, E = QuicStackError> = std::result::Result<T, E>;

#[async_trait]
pub trait QuicFrameProcessor: Send + Sync {
    async fn process_frame(&self, frame: Vec<u8>) -> Result<Vec<u8>>;
}

pub fn default_server_config(
    server_names: &[String],
    limits: QuicServerLimits,
) -> Result<ServerConfig> {
    let names = if server_names.is_empty() {
        vec!["localhost".to_string()]
    } else {
        server_names.to_vec()
    };

    let cert = rcgen::generate_simple_self_signed(names)
        .map_err(|err| QuicStackError::ServerConfig(format!("self-signed cert: {err}")))?;
    let cert_der: CertificateDer<'static> = cert.cert.der().clone();
    let key_der = cert.key_pair.serialize_der();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));

    let mut config = ServerConfig::with_single_cert(vec![cert_der], key)
        .map_err(|err| QuicStackError::ServerConfig(format!("with_single_cert: {err}")))?;

    let mut transport = TransportConfig::default();
    apply_limits(&mut transport, limits);
    config.transport_config(Arc::new(transport));
    Ok(config)
}

pub async fn serve_endpoint<P>(endpoint: Endpoint, processor: Arc<P>, max_frame_bytes: usize)
where
    P: QuicFrameProcessor + 'static,
{
    while let Some(incoming) = endpoint.accept().await {
        let processor = Arc::clone(&processor);
        haceto::task::spawn(async move {
            let connecting = match incoming.accept() {
                Ok(connecting) => connecting,
                Err(_err) => return,
            };
            let _ = serve_connection(connecting, processor, max_frame_bytes).await;
        });
    }
}

pub async fn serve_connection<P>(
    connecting: Connecting,
    processor: Arc<P>,
    max_frame_bytes: usize,
) -> Result<()>
where
    P: QuicFrameProcessor + 'static,
{
    let connection = connecting
        .await
        .map_err(|err| QuicStackError::Accept(format!("connect: {err}")))?;

    loop {
        let (send, recv) = match connection.accept_bi().await {
            Ok(streams) => streams,
            Err(err) => {
                if connection.close_reason().is_some() {
                    return Ok(());
                }
                return Err(QuicStackError::Accept(format!("accept_bi: {err}")));
            }
        };

        let processor = Arc::clone(&processor);
        haceto::task::spawn(async move {
            let _ = handle_bi_stream(send, recv, processor, max_frame_bytes).await;
        });
    }
}

pub async fn run_quic_server<P>(processor: Arc<P>, options: QuicServerOptions) -> Result<()>
where
    P: QuicFrameProcessor + 'static,
{
    let server_config = default_server_config(&options.server_names, options.limits)?;
    let endpoint = Endpoint::server(server_config, options.bind_addr)
        .map_err(|err| QuicStackError::Endpoint(format!("bind {}: {err}", options.bind_addr)))?;
    serve_endpoint(endpoint, processor, options.max_frame_bytes).await;
    Ok(())
}

async fn handle_bi_stream<P>(
    mut send: SendStream,
    mut recv: RecvStream,
    processor: Arc<P>,
    max_frame_bytes: usize,
) -> Result<()>
where
    P: QuicFrameProcessor + 'static,
{
    if max_frame_bytes == 0 {
        return Err(QuicStackError::FrameTooLarge { max: 0 });
    }

    let frame = recv
        .read_to_end(max_frame_bytes)
        .await
        .map_err(|err| QuicStackError::Io(format!("read_to_end: {err}")))?;

    let out = processor.process_frame(frame).await?;
    send.write_all(&out)
        .await
        .map_err(|err| QuicStackError::Io(format!("write_all: {err}")))?;
    send.finish()
        .map_err(|err| QuicStackError::Io(format!("finish: {err}")))?;
    Ok(())
}

fn apply_limits(transport: &mut TransportConfig, limits: QuicServerLimits) {
    transport.max_concurrent_bidi_streams(VarInt::from_u32(limits.max_bidi_streams));
    if let Ok(v) = VarInt::from_u64(limits.stream_receive_window) {
        transport.stream_receive_window(v);
    }
    if let Ok(v) = VarInt::from_u64(limits.receive_window) {
        transport.receive_window(v);
    }
    if limits.keep_alive_ms > 0 {
        transport.keep_alive_interval(Some(Duration::from_millis(limits.keep_alive_ms)));
    }
}

#[cfg(test)]
mod tests {
    use super::{default_server_config, QuicServerLimits};

    #[test]
    fn builds_default_server_config() {
        let cfg = default_server_config(&["localhost".to_string()], QuicServerLimits::default());
        assert!(cfg.is_ok());
    }
}
