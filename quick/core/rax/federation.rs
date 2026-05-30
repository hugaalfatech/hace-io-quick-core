use crate::rax::registry::StreamRegistry;
use crate::rax::lineage::Lineage;

pub struct FederationRax {
    pub node_id: u64,
}

impl FederationRax {
    pub async fn propagate_cancel(
        &self,
        root_stream: u64,
        lineage: &Lineage,
        registry: &mut StreamRegistry,
    ) {
        let targets = lineage.subtree(root_stream);

        // 1. local cancel
        for id in &targets {
            registry.cancel(*id);
        }

        // 2. remote propagation
        for id in targets {
            self.send_cancel(id).await;
        }
    }

    async fn send_cancel(&self, stream_id: u64) {
        // send via Quick FnChannel (control frame)
        // serialize RaxSignal::Cancel
    }
}