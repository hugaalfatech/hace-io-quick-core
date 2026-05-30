use tokio::sync::mpsc;
use crate::stream::FnStream;
use crate::channel::Channel;
use crate::config::QuickConfig;
use crate::error::{QuickResult, QuickError};

pub struct FnListener {
    accept_rx: mpsc::Receiver<FnStream>,
    accept_tx: mpsc::Sender<FnStream>,
    config: QuickConfig,
}

impl FnListener {
    pub async fn bind(_addr: String) -> Self {
        let (tx, rx) = mpsc::channel(1024);

        Self {
            accept_rx: rx,
            accept_tx: tx,
            config: QuickConfig::default(),
        }
    }

    pub async fn accept(&mut self) -> QuickResult<FnStream> {
        self.accept_rx.recv().await.ok_or(QuickError::Closed)
    }

    /// MOCK: simulate incoming connection
    pub async fn inject_stream(&self) -> QuickResult<FnStream> {
        let (a, b) = Channel::new(self.config.channel_buffer);

        let server_stream = FnStream::new(a, self.config.max_packet_size);
        let client_stream = FnStream::new(b, self.config.max_packet_size);

        self.accept_tx
            .send(server_stream)
            .await
            .map_err(|_| QuickError::SendFailed)?;

        Ok(client_stream)
    }
}