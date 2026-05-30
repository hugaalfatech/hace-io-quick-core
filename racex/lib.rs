#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod protocol;
pub mod transport;
pub mod gateway;
pub mod federation;

pub use protocol::{RacexIntent, RacexStream};
pub use transport::{QuicTransport, WebSocketTransport};
pub use gateway::SemanticGateway;