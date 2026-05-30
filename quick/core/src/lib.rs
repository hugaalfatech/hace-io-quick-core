//! Quick Core — refined QUIC transport primitives (internal wrapper).

pub use quinn::{
    ClientConfig, ConnectError, Connecting, Connection, ConnectionError, Endpoint, ReadError,
    RecvStream, SendStream, ServerConfig, TransportConfig, VarInt, WriteError,
};

pub mod congestion {
    pub use quinn::congestion::BbrConfig;
}

pub type QuickNode = Endpoint;
pub type QuickConnection = Connection;
pub type QuickSendStream = SendStream;
pub type QuickRecvStream = RecvStream;
