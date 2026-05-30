use bytes::{Bytes, BytesMut};
use crate::error::{QuickResult, QuickError};
use crate::transport::QuickTransport;
use super::codec::LengthCodec;
use crate::rax::context::RaxContext;

pub struct FrameReader<T: QuickTransport> {
    transport: T,
    buffer: BytesMut,
    codec: LengthCodec,
}

impl<T: QuickTransport> FrameReader<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            buffer: BytesMut::with_capacity(64 * 1024),
            codec: LengthCodec,
        }
    }

    pub async fn next_frame(&mut self) -> QuickResult<Bytes> {
        loop {
            if let Some(frame) = self.codec.decode(&mut self.buffer)
                .map_err(|_| QuickError::RecvFailed)? 
            {
                return Ok(frame);
            }

            let chunk = self.transport.read().await?;
            self.buffer.extend_from_slice(&chunk);
        }
    }

    pub async fn next_frame_with_rax<T: QuickTransport>(
        reader: &mut FrameReader<T>,
        rax: &RaxContext,
    ) -> QuickResult<Bytes> {
        loop {
            if rax.cancel.is_cancelled() {
                return Err(QuickError::Closed);
            }

            if let Some(frame) = reader.codec.decode(&mut reader.buffer)
                .map_err(|_| QuickError::RecvFailed)? 
            {
                return Ok(frame);
            }

            let chunk = reader.transport.read().await?;
            reader.buffer.extend_from_slice(&chunk);
        }
    }
}