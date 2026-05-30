use async_trait::async_trait;
use crate::{channel::Channel, error::{QuickResult, QuickError}, transport::QuickTransport};

pub struct ChannelTransport {
    channel: Channel,
}

#[async_trait]
impl QuickTransport for ChannelTransport {
    async fn read(&mut self) -> QuickResult<Vec<u8>> {
        Ok(self.channel.recv().await?.bytes)
    }

    async fn write(&mut self, data: Vec<u8>) -> QuickResult<()> {
        self.channel.send(crate::packet::Packet::new(data)).await
    }

    async fn close(&mut self) -> QuickResult<()> {
        Ok(())
    }
}