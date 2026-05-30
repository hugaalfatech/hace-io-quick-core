use quinn::{Endpoint, Incoming};
use crate::stream::FnStream;
use crate::transport::QuickTransport;
use crate::error::{QuickResult, QuickError};
use super::transport::QuinnTransport;

pub struct QuinnListener {
    incoming: Incoming,
}

impl QuinnListener {
    pub async fn bind(addr: &str) -> Self {
        let endpoint = Endpoint::server(/* TLS config */, addr.parse().unwrap())
            .unwrap();

        Self {
            incoming: endpoint.incoming,
        }
    }

    pub async fn accept(&mut self) -> QuickResult<FnStream> {
        let conn = self.incoming.next().await
            .ok_or(QuickError::Closed)?
            .await
            .map_err(|_| QuickError::RecvFailed)?;

        let (send, recv) = conn.accept_bi().await
            .map_err(|_| QuickError::RecvFailed)?;

        let transport = QuinnTransport::new(send, recv);

        Ok(FnStream::new(Box::new(transport)))
    }
}