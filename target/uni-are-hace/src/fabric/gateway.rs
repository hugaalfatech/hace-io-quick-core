//! fabric/gateway.rs — NEP Ingress Adapter + FAN Router.
//!
//! Gateway sits between the HTTP bridge / RAC ingress and the Orchestrator.
//! Responsibilities:
//!   1. Validate and normalize incoming AreIntent (FAN lookup, authority prefix)
//!   2. Apply FAN-level routing rules (blocked FANs, alias resolution)
//!   3. Forward to Orchestrator.submit() or Orchestrator.submit_await()
//!   4. Bridge to RAC transport for cross-node dispatch (feature=rac)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tokio::sync::RwLock;
use tracing::{debug, warn};

use crate::{
    core::orch::Orchestrator,
    types::{AreIntent, AreResult},
};

// ─── FanRule ──────────────────────────────────────────────────────────────────

/// Routing rule for a specific FAN.
#[derive(Debug, Clone)]
pub enum FanRule {
    /// Route to the given FAN (identity or alias).
    Allow { resolved_fan: String },
    /// Block this FAN — return error without dispatching.
    Block  { reason: String },
    /// Re-route to another FAN (alias).
    Alias  { target_fan: String },
}

// ─── Gateway ──────────────────────────────────────────────────────────────────

/// NEP ingress adapter — validates, routes, and submits intents.
pub struct Gateway {
    /// The underlying orchestrator.
    orch:      Arc<Orchestrator>,
    /// FAN-level routing rules.
    rules:     RwLock<HashMap<String, FanRule>>,
    /// Globally blocked authority prefixes.
    blocked_authorities: RwLock<HashSet<String>>,
}

impl Gateway {
    pub fn new(orch: Arc<Orchestrator>) -> Self {
        Self {
            orch,
            rules:               RwLock::new(HashMap::new()),
            blocked_authorities: RwLock::new(HashSet::new()),
        }
    }

    // ─── Rule management ──────────────────────────────────────────────────────

    /// Register a FAN routing rule.
    pub async fn add_rule(&self, fan: impl Into<String>, rule: FanRule) {
        self.rules.write().await.insert(fan.into(), rule);
    }

    /// Block a FAN globally.
    pub async fn block_fan(&self, fan: impl Into<String>, reason: &str) {
        self.add_rule(fan, FanRule::Block { reason: reason.to_string() }).await;
    }

    /// Alias one FAN to another.
    pub async fn alias_fan(&self, from: impl Into<String>, to: impl Into<String>) {
        let target = to.into();
        self.add_rule(from, FanRule::Alias { target_fan: target }).await;
    }

    /// Block an authority prefix (e.g. "WASM://" for root intents).
    pub async fn block_authority(&self, prefix: impl Into<String>) {
        self.blocked_authorities.write().await.insert(prefix.into());
    }

    // ─── Intent ingestion ─────────────────────────────────────────────────────

    /// Ingest an intent: validate → route → submit to orchestrator (fire-and-forget).
    /// Returns the monotonic sequence number assigned to the intent.
    pub async fn ingest(&self, intent: AreIntent) -> Result<u64, String> {
        let resolved = self.resolve(intent).await?;
        self.orch.submit(resolved).await
    }

    /// Ingest and await the result (synchronous path for HTTP bridge).
    pub async fn ingest_await(&self, intent: AreIntent) -> Result<AreResult, String> {
        let resolved = self.resolve(intent).await?;
        self.orch.submit_await(resolved).await
    }

    // ─── Resolve = validate + route ───────────────────────────────────────────

    async fn resolve(&self, mut intent: AreIntent) -> Result<AreIntent, String> {
        // 1. Authority block check
        {
            let blocked = self.blocked_authorities.read().await;
            if blocked.iter().any(|b| intent.authority.starts_with(b.as_str())) {
                warn!("[GATEWAY] blocked authority={}", intent.authority);
                return Err(format!("GATEWAY_AUTH_BLOCKED: {}", intent.authority));
            }
        }

        // 2. FAN rule resolution
        let rules = self.rules.read().await;
        let fan   = intent.fan.clone();

        match rules.get(&fan) {
            Some(FanRule::Block { reason }) => {
                warn!("[GATEWAY] blocked fan={} reason={}", fan, reason);
                return Err(format!("GATEWAY_FAN_BLOCKED [{fan}]: {reason}"));
            }
            Some(FanRule::Alias { target_fan }) => {
                debug!("[GATEWAY] alias fan={} => {}", fan, target_fan);
                intent.fan = target_fan.clone();
            }
            Some(FanRule::Allow { resolved_fan }) => {
                intent.fan = resolved_fan.clone();
            }
            None => {
                // No explicit rule — pass through
            }
        }

        // 3. Basic FAN validation (non-empty, no whitespace)
        let fan_trimmed = intent.fan.trim().to_string();
        if fan_trimmed.is_empty() {
            return Err("GATEWAY_INVALID_FAN: empty".to_string());
        }
        intent.fan = fan_trimmed;

        // 4. Authority validation (non-empty)
        if intent.authority.trim().is_empty() {
            return Err("GATEWAY_INVALID_AUTHORITY: empty".to_string());
        }

        debug!("[GATEWAY] resolved fan={} auth={} prio={}",
               intent.fan, intent.authority, intent.priority);

        Ok(intent)
    }

    // ─── Shortcuts ────────────────────────────────────────────────────────────

    /// Reference to the underlying Orchestrator.
    pub fn orchestrator(&self) -> &Arc<Orchestrator> {
        &self.orch
    }

    /// Apply canonical defaults:
    ///   - Block raw WASM authority at root ingress
    ///   - Block internal kernel FANs from external callers
    pub async fn apply_canonical_rules(&self) {
        self.block_authority("WASM://").await;
        self.block_fan("_internal.shutdown", "reserved").await;
        self.block_fan("_internal.debug", "reserved").await;
    }
}
