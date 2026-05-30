use bytes::{Bytes, BytesMut};
use crate::error::{QuickResult, QuickError};
use crate::transport::QuickTransport;
use super::codec::LengthCodec;

pub struct FrameWriter<T: QuickTransport> {
    transport: T,
    buffer: BytesMut,
    codec: LengthCodec,
}

impl<T: QuickTransport> FrameWriter<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            buffer: BytesMut::with_capacity(64 * 1024),
            codec: LengthCodec,
        }
    }

    pub async fn send_frame(&mut self, data: Bytes) -> QuickResult<()> {
        self.codec.encode(data, &mut self.buffer)
            .map_err(|_| QuickError::SendFailed)?;

        self.transport.write(self.buffer.split().to_vec()).await
    }
}