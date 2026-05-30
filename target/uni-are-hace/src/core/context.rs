//! core/context.rs — DIM (Dynamic Intelligence Memory) execution context lock.
//!
//! Provides a per-intent context snapshot that is locked before execution
//! and released after ZE + MLB commit. Prevents concurrent mutation of
//! execution state for the same causal chain.

use std::sync::Arc;
use tokio::sync::Mutex;

// ─── DimSnapshot ─────────────────────────────────────────────────────────────

/// Lightweight DIM snapshot for one execution slot.
/// In full Cosda runtime this would carry the actor's DIM overlay.
#[derive(Debug, Clone, Default)]
pub struct DimSnapshot {
    pub authority:   String,
    pub fan:         String,
    pub depth:       u32,
    pub parent_ze:   Option<String>,
    pub locked:      bool,
}

impl DimSnapshot {
    pub fn new(authority: &str, fan: &str) -> Self {
        Self {
            authority: authority.to_owned(),
            fan:       fan.to_owned(),
            depth:     0,
            parent_ze: None,
            locked:    false,
        }
    }

    /// Lock the snapshot before execution starts.
    pub fn lock(&mut self) {
        self.locked = true;
    }

    /// Release the snapshot after causal commit.
    pub fn release(&mut self) {
        self.locked = false;
    }

    pub fn with_depth(mut self, depth: u32) -> Self {
        self.depth = depth;
        self
    }

    pub fn with_parent_ze(mut self, ze: String) -> Self {
        self.parent_ze = Some(ze);
        self
    }
}

// ─── ContextSlot ─────────────────────────────────────────────────────────────

/// A mutex-guarded DIM slot.
/// Orchestrator acquires this before executing each intent.
pub type ContextSlot = Arc<Mutex<DimSnapshot>>;

pub fn new_slot(authority: &str, fan: &str) -> ContextSlot {
    Arc::new(Mutex::new(DimSnapshot::new(authority, fan)))
}
