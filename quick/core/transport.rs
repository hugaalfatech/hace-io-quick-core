use async_trait::async_trait;
use crate::error::QuickResult;

#[async_trait]
pub trait QuickTransport: Send + Sync {
    async fn read(&mut self) -> QuickResult<Vec<u8>>;
    async fn write(&mut self, data: Vec<u8>) -> QuickResult<()>;
    async fn close(&mut self) -> QuickResult<()>;
}