use quick_core::Connection;

use crate::{error::Result, stream::FnChannel};

#[derive(Clone)]
pub struct QuickSession {
    conn: Connection,
}

impl QuickSession {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub async fn open_fn_channel(&self) -> Result<FnChannel> {
        let (send, recv) = self.conn.open_bi().await?;
        Ok(FnChannel::new(send, recv))
    }
}
