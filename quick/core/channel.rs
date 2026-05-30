use tokio::sync::mpsc;
use crate::packet::Packet;
use crate::error::{QuickError, QuickResult};

pub struct Channel {
    tx: mpsc::Sender<Packet>,
    rx: mpsc::Receiver<Packet>,
}

impl Channel {
    pub fn new(buffer: usize) -> (Self, Self) {
        let (tx1, rx1) = mpsc::channel(buffer);
        let (tx2, rx2) = mpsc::channel(buffer);

        let a = Channel { tx: tx1, rx: rx2 };
        let b = Channel { tx: tx2, rx: rx1 };

        (a, b)
    }

    pub async fn send(&self, pkt: Packet) -> QuickResult<()> {
        self.tx.send(pkt).await.map_err(|_| QuickError::SendFailed)
    }

    pub async fn recv(&mut self) -> QuickResult<Packet> {
        self.rx.recv().await.ok_or(QuickError::RecvFailed)
    }
}