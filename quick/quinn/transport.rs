use async_trait::async_trait;
use bytes::Bytes;
use quinn::{RecvStream, SendStream};
use crate::error::{QuickError, QuickResult};
use crate::transport::QuickTransport;

pub struct QuinnTransport {
    send: SendStream,
    recv: RecvStream,
}

impl QuinnTransport {
    pub fn new(send: SendStream, recv: RecvStream) -> Self {
        Self { send, recv }
    }
}

#[async_trait]
impl QuickTransport for QuinnTransport {
    async fn read(&mut self) -> QuickResult<Vec<u8>> {
        let chunk = self.recv.read_chunk(64 * 1024, true)
            .await
            .map_err(|_| QuickError::RecvFailed)?;

        match chunk {
            Some(c) => Ok(c.bytes.to_vec()),
            None => Err(QuickError::Closed),
        }
    }

    async fn write(&mut self, data: Vec<u8>) -> QuickResult<()> {
        self.send.write_all(&data)
            .await
            .map_err(|_| QuickError::SendFailed)?;

        self.send.flush().await
            .map_err(|_| QuickError::SendFailed)
    }

    async fn close(&mut self) -> QuickResult<()> {
        self.send.finish().await
            .map_err(|_| QuickError::Closed)
    }
}