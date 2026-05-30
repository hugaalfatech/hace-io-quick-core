use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::types::{ArtifactRef, LoadedInstance};

#[derive(Clone)]
pub struct CacheEntry {
    pub artifact: ArtifactRef,
    pub instance: Arc<dyn LoadedInstance>,
    pub loaded_at: Instant,
    pub last_used: Instant,
    last_touch: u64,
}

pub struct InstanceCache {
    ttl: Duration,
    max_entries: usize,
    touch_counter: u64,
    entries: HashMap<String, CacheEntry>,
}

impl InstanceCache {
    pub fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            ttl,
            max_entries: max_entries.max(1),
            touch_counter: 0,
            entries: HashMap::new(),
        }
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&mut self, artifact_id: &str) -> Option<CacheEntry> {
        let now = Instant::now();
        self.touch_counter = self.touch_counter.saturating_add(1);

        let entry = self.entries.get_mut(artifact_id)?;
        entry.last_used = now;
        entry.last_touch = self.touch_counter;
        Some(entry.clone())
    }

    pub fn insert(
        &mut self,
        artifact: ArtifactRef,
        instance: Arc<dyn LoadedInstance>,
    ) -> Vec<Arc<dyn LoadedInstance>> {
        let now = Instant::now();
        self.touch_counter = self.touch_counter.saturating_add(1);

        let entry = CacheEntry {
            artifact: artifact.clone(),
            instance,
            loaded_at: now,
            last_used: now,
            last_touch: self.touch_counter,
        };

        self.entries.insert(artifact.id.clone(), entry);
        self.evict_lru()
    }

    pub fn evict_expired(&mut self) -> Vec<Arc<dyn LoadedInstance>> {
        if self.ttl.is_zero() {
            return Vec::new();
        }

        let now = Instant::now();
        let mut expired_ids = Vec::new();

        for (id, entry) in &self.entries {
            if now.duration_since(entry.last_used) >= self.ttl {
                expired_ids.push(id.clone());
            }
        }

        let mut evicted = Vec::new();
        for id in expired_ids {
            if let Some(entry) = self.entries.remove(&id) {
                evicted.push(entry.instance);
            }
        }

        evicted
    }

    fn evict_lru(&mut self) -> Vec<Arc<dyn LoadedInstance>> {
        let mut evicted = Vec::new();

        while self.entries.len() > self.max_entries {
            let lru_id = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_touch)
                .map(|(id, _)| id.clone());

            if let Some(id) = lru_id {
                if let Some(entry) = self.entries.remove(&id) {
                    evicted.push(entry.instance);
                }
            } else {
                break;
            }
        }

        evicted
    }
}
