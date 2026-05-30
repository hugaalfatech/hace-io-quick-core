pub mod codec;
pub mod core;
pub mod error;
pub mod handoff;
pub mod identity_bridge;
pub mod pool;
pub mod rax_control;
pub mod security;
pub mod session;
pub mod stream;
pub mod teleport;

#[cfg(feature = "ultra-stream")]
pub mod ultra_stream;

#[cfg(feature = "quic-stack")]
pub mod quic_stack;

pub use codec::{decode_aton, encode_atrino};
pub use core::{QuickCore, QuickEndpoint, QuickEndpointConfig, RouteResolver, RouteTarget};
pub use error::{QuickError, Result};
pub use handoff::{encode_handoff_header, CvidFragment, QuickHandoff, WireHeader};
pub use identity_bridge::{QuickIdentityBridge, QuickIdentityHeader, TicketVerifier, TransportParam, CVID_TICKET_PARAM_ID};
pub use pool::SessionPool;
pub use security::{NoopRcHashVerifier, NoopTokenVerifier, QuickSecurity, RcHashVerifier, TokenVerifier};
pub use session::QuickSession;
pub use stream::FnChannel;
pub use teleport::fn_teleport;

#[cfg(feature = "ultra-stream")]
pub use ultra_stream::QuickUltraStream;

#[cfg(feature = "quic-stack")]
pub use quic_stack::{
    default_server_config, run_quic_server, serve_connection, serve_endpoint, QuicFrameProcessor,
    QuicServerLimits, QuicServerOptions, QuicStackError,
};
