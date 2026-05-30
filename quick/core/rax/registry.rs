use std::collections::HashMap;
use crate::rax::context::RaxContext;

pub struct StreamRegistry {
    pub streams: HashMap<u64, RaxContext>,
}

impl StreamRegistry {
    pub fn new() -> Self {
        Self {
            streams: HashMap::new(),
        }
    }

    pub fn register(&mut self, id: u64, ctx: RaxContext) {
        self.streams.insert(id, ctx);
    }

    pub fn cancel(&mut self, id: u64) {
        if let Some(ctx) = self.streams.get(&id) {
            ctx.cancel.cancel();
        }
    }
}