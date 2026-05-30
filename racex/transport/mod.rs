pub struct QuicTransport;

impl QuicTransport {
    pub fn connect(&self, _addr: &str) -> Result<(), String> {
        Ok(())
    }
}

pub struct WebSocketTransport;

impl WebSocketTransport {
    pub fn connect(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }
}