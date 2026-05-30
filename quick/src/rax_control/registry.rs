use dashmap::DashMap;
use std::sync::Arc;
use haceto::sync::Mutex;

#[derive(Debug)]
pub struct StreamState {
    pub priority: u8,
    pub cancelled: bool,
    pub paused: bool,
}

impl Default for StreamState {
    fn default() -> Self {
        Self {
            priority: 5,
            cancelled: false,
            paused: false,
        }
    }
}

#[derive(Default)]
pub struct StreamRegistry {
    inner: DashMap<u64, Arc<Mutex<StreamState>>>,
}

impl StreamRegistry {
    pub fn register(&self, id: u64) {
        self.inner
            .insert(id, Arc::new(Mutex::new(StreamState::default())));
    }

    pub fn register_with_priority(&self, id: u64, priority: u8) {
        self.inner.insert(
            id,
            Arc::new(Mutex::new(StreamState {
                priority,
                ..StreamState::default()
            })),
        );
    }

    pub fn get(&self, id: &u64) -> Option<Arc<Mutex<StreamState>>> {
        self.inner.get(id).map(|v| v.clone())
    }

    pub fn unregister(&self, id: &u64) {
        self.inner.remove(id);
    }
}
