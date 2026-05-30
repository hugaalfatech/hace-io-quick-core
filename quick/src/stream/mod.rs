use quick_core::{RecvStream, SendStream};

use crate::error::Result;

const DEFAULT_MAX_ATON_BYTES: usize = 1024 * 1024;

pub struct FnChannel {
    send: SendStream,
    recv: RecvStream,
}

impl FnChannel {
    pub fn new(send: SendStream, recv: RecvStream) -> Self {
        Self { send, recv }
    }

    pub async fn send_atrino(&mut self, data: Vec<u8>) -> Result<()> {
        self.send.write_all(&data).await?;
        self.send
            .finish()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        Ok(())
    }

    pub async fn recv_aton(&mut self) -> Result<Vec<u8>> {
        self.recv_aton_with_limit(DEFAULT_MAX_ATON_BYTES).await
    }

    pub async fn recv_aton_with_limit(&mut self, max_bytes: usize) -> Result<Vec<u8>> {
        let res = self
            .recv
            .read_to_end(max_bytes)
            .await
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        Ok(res)
    }
}
