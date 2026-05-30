use crate::channel::Channel;
use crate::packet::Packet;
use crate::error::{QuickError, QuickResult};
use crate::transport::QuickTransport;
use bytes::Bytes;
use crate::frame::{reader::FrameReader, writer::FrameWriter};
use crate::rax::context::RaxContext;

pub struct FnStream {
    reader: FrameReader<Box<dyn QuickTransport>>,
    writer: FrameWriter<Box<dyn QuickTransport>>,
    rax: RaxContext,
}

impl FnStream {
    pub fn new(inner: Box<dyn QuickTransport>, stream_id: u32) -> Self {
        Self {
            reader: FrameReader::new(inner.clone()),
            writer: FrameWriter::new(inner),
            rax: RaxContext::new(stream_id),
        }
    }

    pub async fn read_frame(&mut self) -> QuickResult<Bytes> {
        next_frame_with_rax(&mut self.reader, &self.rax).await
    }

    pub fn cancel(&self) {
        self.rax.cancel.cancel();
    }

    pub fn set_priority(&mut self, p: u8) {
        self.rax.priority = p;
    }
}