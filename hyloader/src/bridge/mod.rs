use std::time::Instant;

use crate::error::Result;
use crate::types::ExecutionCapsule;

#[derive(Debug, Clone)]
pub struct HandoffReceipt {
    pub root_artifact: String,
    pub handed_off_at: Instant,
    pub target: String,
    pub processed_artifacts: usize,
    pub output_hash: Option<[u8; 32]>,
    pub ze_event_hash: Option<[u8; 32]>,
}

pub trait ExecutionBridge: Send + Sync {
    fn handoff(&self, capsule: ExecutionCapsule) -> Result<HandoffReceipt>;
}

#[derive(Debug, Default)]
pub struct NoopExecutionBridge;

impl ExecutionBridge for NoopExecutionBridge {
    fn handoff(&self, capsule: ExecutionCapsule) -> Result<HandoffReceipt> {
        Ok(HandoffReceipt {
            root_artifact: capsule.graph.root.clone(),
            handed_off_at: Instant::now(),
            target: "noop::executor".to_owned(),
            processed_artifacts: capsule.linked.order.len(),
            output_hash: None,
            ze_event_hash: None,
        })
    }
}

#[cfg(feature = "full-stack")]
mod full_stack;
#[cfg(feature = "full-stack")]
pub use full_stack::{FullStackBridge, FullStackBridgeConfig};
