use std::sync::Arc;

use dashmap::DashMap;

use crate::{core::QuickEndpoint, error::Result, session::QuickSession};

pub struct SessionPool {
    endpoint: Arc<QuickEndpoint>,
    pool: DashMap<String, QuickSession>,
}

impl SessionPool {
    pub fn new(endpoint: Arc<QuickEndpoint>) -> Self {
        Self {
            endpoint,
            pool: DashMap::new(),
        }
    }

    pub async fn get_or_connect(&self, addr: &str, server_name: &str) -> Result<QuickSession> {
        if let Some(s) = self.pool.get(addr) {
            return Ok(s.clone());
        }

        let session = self.endpoint.connect(addr, server_name).await?;
        self.pool.insert(addr.to_string(), session.clone());
        Ok(session)
    }

    pub async fn get_or_connect_comet(&self, addr: &str) -> Result<QuickSession> {
        self.get_or_connect(addr, "comet").await
    }
}
