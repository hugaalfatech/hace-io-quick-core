use bytes::Bytes;
use quick_core::SendStream;

pub struct QuickUltraStream {
    stream: SendStream,
}

impl QuickUltraStream {
    pub fn new(stream: SendStream) -> Self {
        Self { stream }
    }

    #[inline(always)]
    pub async fn send(&mut self, data: Bytes) {
        let _ = self.stream.write_all(&data).await;
    }
}
