use thiserror::Error;

#[derive(Error, Debug)]
pub enum QuickError {
    #[error("addr parse error: {0}")]
    AddrParse(#[from] std::net::AddrParseError),
    #[error("connect error: {0}")]
    Connect(#[from] quick_core::ConnectError),
    #[error("connection error: {0}")]
    Connection(#[from] quick_core::ConnectionError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("codec error: {0}")]
    Codec(#[from] bincode::Error),
    #[error("read error: {0}")]
    Read(#[from] quick_core::ReadError),
    #[error("write error: {0}")]
    Write(#[from] quick_core::WriteError),
    #[error("config error: {0}")]
    Config(String),
    #[error("unauthorized")]
    Unauthorized,
    #[error("route not found")]
    RouteNotFound,
}

pub type Result<T> = std::result::Result<T, QuickError>;
