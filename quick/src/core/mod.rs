use std::{
    net::SocketAddr,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use quick_core::{ClientConfig, Endpoint, TransportConfig, VarInt};

use crate::{
    error::{QuickError, Result},
    handoff::{encode_handoff_header, CvidFragment, QuickHandoff},
    identity_bridge::{QuickIdentityBridge, QuickIdentityHeader, TicketVerifier},
    pool::SessionPool,
    session::QuickSession,
    stream::FnChannel,
};

#[derive(Debug, Clone, Copy)]
pub enum CongestionController {
    Default,
    Bbr,
}

#[derive(Debug, Clone, Copy)]
pub struct QuickEndpointConfig {
    pub enable_0rtt: bool,
    pub keep_alive_interval: Option<Duration>,
    pub max_concurrent_bidi_streams: u32,
    pub max_concurrent_uni_streams: u32,
    pub congestion: CongestionController,
}

impl Default for QuickEndpointConfig {
    fn default() -> Self {
        Self {
            enable_0rtt: true,
            keep_alive_interval: Some(Duration::from_secs(10)),
            max_concurrent_bidi_streams: 10_000,
            max_concurrent_uni_streams: 10_000,
            congestion: CongestionController::Bbr,
        }
    }
}

impl QuickEndpointConfig {
    pub fn apply_transport(&self, transport: &mut TransportConfig) {
        if let Some(interval) = self.keep_alive_interval {
            transport.keep_alive_interval(Some(interval));
        }
        transport.max_concurrent_bidi_streams(VarInt::from_u32(self.max_concurrent_bidi_streams));
        transport.max_concurrent_uni_streams(VarInt::from_u32(self.max_concurrent_uni_streams));

        if matches!(self.congestion, CongestionController::Bbr) {
            #[cfg(feature = "bbr")]
            {
                transport.congestion_controller_factory(Arc::new(
                    quick_core::congestion::BbrConfig::default(),
                ));
            }
        }
    }
}

pub struct QuickEndpoint {
    inner: Endpoint,
    config: QuickEndpointConfig,
}

impl QuickEndpoint {
    pub fn new(inner: Endpoint, config: QuickEndpointConfig) -> Self {
        Self { inner, config }
    }

    pub fn client(
        bind_addr: SocketAddr,
        mut client_config: ClientConfig,
        config: QuickEndpointConfig,
    ) -> Result<Self> {
        let mut transport = TransportConfig::default();
        config.apply_transport(&mut transport);
        client_config.transport_config(Arc::new(transport));
        if config.enable_0rtt {
            // NOTE: enable_0rtt is not available in current quinn client config.
            // Keep the flag for forward compatibility, but no-op here.
        }

        let mut endpoint = Endpoint::client(bind_addr)?;
        endpoint.set_default_client_config(client_config);

        Ok(Self::new(endpoint, config))
    }

    pub fn inner(&self) -> &Endpoint {
        &self.inner
    }

    pub fn config(&self) -> QuickEndpointConfig {
        self.config
    }

    pub async fn connect(&self, addr: &str, server_name: &str) -> Result<QuickSession> {
        let connecting = self.inner.connect(addr.parse()?, server_name)?;
        let connection = connecting.await?;
        Ok(QuickSession::new(connection))
    }

    pub async fn connect_comet(&self, addr: &str) -> Result<QuickSession> {
        self.connect(addr, "comet").await
    }
}

#[derive(Clone, Debug)]
pub struct RouteTarget {
    pub addr: String,
    pub server_name: String,
}

pub trait RouteResolver: Send + Sync {
    fn resolve(&self, rna_id: &[u8; 32]) -> Option<RouteTarget>;
}

pub struct QuickCore {
    pool: Arc<SessionPool>,
    resolver: Arc<dyn RouteResolver>,
    min_atp: f32,
}

impl QuickCore {
    pub fn new(pool: Arc<SessionPool>, resolver: Arc<dyn RouteResolver>, min_atp: f32) -> Self {
        Self {
            pool,
            resolver,
            min_atp,
        }
    }

    pub fn verify_cvid(&self, cvid: &CvidFragment) -> bool {
        if cvid.atp < self.min_atp {
            return false;
        }

        if cvid.expiry == 0 {
            return true;
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        now <= cvid.expiry
    }

    pub async fn open_fn_channel(&self, handoff: &QuickHandoff) -> Result<FnChannel> {
        if !self.verify_cvid(&handoff.cvid_fragment) {
            return Err(QuickError::Unauthorized);
        }

        let route = self
            .resolver
            .resolve(&handoff.rna_id)
            .ok_or(QuickError::RouteNotFound)?;

        let session = self
            .pool
            .get_or_connect(&route.addr, &route.server_name)
            .await?;

        let (mut send, recv) = session.connection().open_bi().await?;
        let header = encode_handoff_header(handoff)?;
        send.write_all(&header).await?;

        Ok(FnChannel::new(send, recv))
    }

    pub async fn open_fn_channel_with_identity<V: TicketVerifier>(
        &self,
        handoff: &QuickHandoff,
        identity: &QuickIdentityHeader,
        bridge: &QuickIdentityBridge<V>,
    ) -> Result<FnChannel> {
        if !bridge.validate_on_wire(identity) {
            return Err(QuickError::Unauthorized);
        }

        // TODO: inject identity transport parameters during QUIC handshake.
        self.open_fn_channel(handoff).await
    }
}
