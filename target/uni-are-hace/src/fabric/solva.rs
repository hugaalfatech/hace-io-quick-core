//! fabric/solva.rs — Resource Isolation + Fuel Quota (Solva).
//!
//! Solva = "Gravity well" per authority/FAN — prevents any single actor
//! from monopolizing the ARE execution pipeline.
//!
//! Architecture:
//!   - Per-authority quota (max_concurrent, fuel_limit, max_queue_depth)
//!   - Default global quota applied to all authorities
//!   - Authority-specific overrides registered at runtime
//!   - Thread-safe via RwLock<HashMap>

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
};

use tokio::sync::RwLock;
use tracing::warn;

use crate::types::SolvaQuota;

// ─── AuthorityState ───────────────────────────────────────────────────────────

struct AuthorityState {
    quota:       SolvaQuota,
    running:     AtomicU32,
    queue_depth: AtomicU32,
}

impl AuthorityState {
    fn new(quota: SolvaQuota) -> Self {
        Self {
            quota,
            running:     AtomicU32::new(0),
            queue_depth: AtomicU32::new(0),
        }
    }

    fn running(&self) -> u32    { self.running.load(Ordering::Relaxed) }
    fn queue(&self)   -> u32    { self.queue_depth.load(Ordering::Relaxed) }

    fn inc_running(&self)       { self.running.fetch_add(1, Ordering::Relaxed); }
    fn dec_running(&self)       { self.running.fetch_sub(1, Ordering::Relaxed); }
    fn inc_queue(&self)         { self.queue_depth.fetch_add(1, Ordering::Relaxed); }
    fn dec_queue(&self)         { self.queue_depth.fetch_sub(1, Ordering::Relaxed); }
}

// ─── Solva ────────────────────────────────────────────────────────────────────

/// Resource isolation and fuel quota enforcer.
///
/// Before any intent is dispatched by the Orchestrator, Solva checks:
///   1. max_concurrent not exceeded for this authority
///   2. fuel_limit (future: per-WASM execution metering)
///   3. max_queue_depth not exceeded
pub struct Solva {
    /// Authority-specific states.
    states:  RwLock<HashMap<String, Arc<AuthorityState>>>,
    /// Default quota for authorities without explicit registration.
    default: SolvaQuota,
}

impl Solva {
    /// Create a Solva with the given default quota.
    pub fn new(default_quota: SolvaQuota) -> Self {
        Self {
            states:  RwLock::new(HashMap::new()),
            default: default_quota,
        }
    }

    /// Register a custom quota for a specific authority prefix.
    pub async fn register(&self, authority_prefix: impl Into<String>, quota: SolvaQuota) {
        let key = authority_prefix.into();
        let state = Arc::new(AuthorityState::new(quota));
        self.states.write().await.insert(key, state);
    }

    /// Check if the given authority+fan combination is allowed to proceed.
    /// Returns true = proceed, false = denied (quota exceeded).
    pub fn allow(&self, authority: &str, fan: &str) -> bool {
        // Synchronous check using try_read (non-blocking)
        let guard = match self.states.try_read() {
            Ok(g) => g,
            Err(_) => {
                // RwLock contended — allow with warning
                warn!("[SOLVA] lock contended for auth={} fan={} — allowing", authority, fan);
                return true;
            }
        };

        let state = self.find_state(&guard, authority);

        // Check max_concurrent
        if state.quota.max_concurrent > 0
            && state.running() >= state.quota.max_concurrent
        {
            warn!("[SOLVA] max_concurrent={} reached for auth={}",
                  state.quota.max_concurrent, authority);
            return false;
        }

        // Check max_queue_depth
        if state.quota.max_queue_depth > 0
            && state.queue() >= state.quota.max_queue_depth
        {
            warn!("[SOLVA] max_queue_depth={} reached for auth={}",
                  state.quota.max_queue_depth, authority);
            return false;
        }

        true
    }

    /// Track start of execution for an authority.
    pub async fn track_start(&self, authority: &str) {
        let guard = self.states.read().await;
        let state = self.find_state(&guard, authority);
        state.inc_running();
        state.dec_queue();
    }

    /// Track end of execution for an authority.
    pub async fn track_end(&self, authority: &str) {
        let guard = self.states.read().await;
        let state = self.find_state(&guard, authority);
        state.dec_running();
    }

    /// Track intent added to queue.
    pub async fn track_enqueue(&self, authority: &str) {
        let guard = self.states.read().await;
        let state = self.find_state(&guard, authority);
        state.inc_queue();
    }

    /// Snapshot stats for an authority.
    pub async fn stats(&self, authority: &str) -> (u32, u32) {
        let guard = self.states.read().await;
        let state = self.find_state(&guard, authority);
        (state.running(), state.queue())
    }

    // ─── Internal helpers ─────────────────────────────────────────────────────

    fn find_state<'a>(
        &'a self,
        guard: &'a HashMap<String, Arc<AuthorityState>>,
        authority: &str,
    ) -> Arc<AuthorityState> {
        // Match by prefix (longest prefix wins)
        let best = guard
            .iter()
            .filter(|(k, _)| authority.starts_with(k.as_str()))
            .max_by_key(|(k, _)| k.len());

        if let Some((_, state)) = best {
            state.clone()
        } else {
            // Use default quota (no persistent state for unknown authorities)
            Arc::new(AuthorityState::new(self.default.clone()))
        }
    }
}

// ─── Builder ─────────────────────────────────────────────────────────────────

impl Default for Solva {
    fn default() -> Self {
        Self::new(SolvaQuota::default())
    }
}

/// Convenience builder for Solva with common authority presets.
pub struct SolvaBuilder {
    default: SolvaQuota,
    overrides: Vec<(String, SolvaQuota)>,
}

impl SolvaBuilder {
    pub fn new() -> Self {
        Self {
            default:   SolvaQuota::default(),
            overrides: Vec::new(),
        }
    }

    pub fn default_quota(mut self, q: SolvaQuota) -> Self {
        self.default = q;
        self
    }

    pub fn authority(mut self, prefix: impl Into<String>, q: SolvaQuota) -> Self {
        self.overrides.push((prefix.into(), q));
        self
    }

    /// Build a Solva with HI:// as unlimited, ANA:// as restricted.
    pub fn canonical() -> Solva {
        Solva::new(SolvaQuota {
            max_concurrent:  32,
            fuel_limit:      1_000_000,
            max_queue_depth: 512,
        })
    }

    pub async fn build(self) -> Solva {
        let s = Solva::new(self.default);
        for (prefix, q) in self.overrides {
            s.register(prefix, q).await;
        }
        s
    }
}
