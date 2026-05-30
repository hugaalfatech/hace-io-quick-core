//! Shared types for uni-are-hace.
//! All intent flow artifacts are defined here.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

// ─── AreIntent ────────────────────────────────────────────────────────────────

/// Intent issued to the ARE execution target.
/// FAN = Function Address Name (routes to NEP inside haceto).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AreIntent {
    /// FAN — NEP routing key (e.g. "echo", "wasm.run")
    pub fan: String,
    /// Raw payload (UTF-8 or binary via base64)
    pub data: String,
    /// Authority string (e.g. "HI://Sodina", "ANA://local")
    pub authority: String,
    /// Scheduling priority: 0..255 (higher = higher priority)
    #[serde(default = "default_priority")]
    pub priority: u8,
    /// Unix timestamp (ms) — used for FIFO within same priority
    #[serde(default)]
    pub timestamp_ms: i64,
}

fn default_priority() -> u8 { 10 }

// ─── ScheduledIntent ─────────────────────────────────────────────────────────

/// Wrapper for BinaryHeap scheduling.
/// Ordering: higher priority first; same priority → earlier timestamp first.
#[derive(Debug, Clone)]
pub struct ScheduledIntent {
    pub intent: AreIntent,
    /// Monotonic sequence number (tie-break within same priority+ts)
    pub seq: u64,
}

impl ScheduledIntent {
    pub fn new(intent: AreIntent, seq: u64) -> Self {
        Self { intent, seq }
    }
}

impl Ord for ScheduledIntent {
    fn cmp(&self, other: &Self) -> Ordering {
        self.intent.priority
            .cmp(&other.intent.priority)
            .then_with(|| other.intent.timestamp_ms.cmp(&self.intent.timestamp_ms))
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

impl PartialOrd for ScheduledIntent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) }
}

impl Eq for ScheduledIntent {}

impl PartialEq for ScheduledIntent {
    fn eq(&self, other: &Self) -> bool { self.seq == other.seq }
}

// ─── AreResult ────────────────────────────────────────────────────────────────

/// Result of a successful dispatch through the ARE pipeline.
///
/// Task 5: `ze_signed` carries a deterministic SHA-256 fingerprint of the
/// execution proof: sha256(ze_hash_bytes || mlb_idx.to_le_bytes()).
/// Replace with rr-ze-lite ed25519 signature when feature=zes is wired.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AreResult {
    pub fan:       String,
    pub output:    Vec<u8>,
    /// ZE hash (hex string from haceto SHA-256 trace).
    pub ze_hash:   String,
    /// Signed fingerprint of the ZE proof (sha256 of ze_hash + mlb_idx).
    /// None if signing was skipped (fire-and-forget path).
    pub ze_signed: Option<[u8; 32]>,
    /// MLB block index at time of execution.
    pub mlb_idx:   u64,
}

impl AreResult {
    /// Compute and set `ze_signed` from `ze_hash` + `mlb_idx`.
    /// Uses SHA-256: sign(ze_hex_bytes || mlb_idx_le).
    pub fn with_sign(mut self) -> Self {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(self.ze_hash.as_bytes());
        h.update(self.mlb_idx.to_le_bytes());
        let result: [u8; 32] = h.finalize().into();
        self.ze_signed = Some(result);
        self
    }

    /// Verify the `ze_signed` field against `ze_hash` + `mlb_idx`.
    pub fn verify_sign(&self) -> bool {
        use sha2::{Digest, Sha256};
        let Some(signed) = self.ze_signed else { return false; };
        let mut h = Sha256::new();
        h.update(self.ze_hash.as_bytes());
        h.update(self.mlb_idx.to_le_bytes());
        let expected: [u8; 32] = h.finalize().into();
        expected == signed
    }
}

// ─── SolvaQuota ───────────────────────────────────────────────────────────────

/// Per-authority fuel quota enforced by Solva.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SolvaQuota {
    /// Max concurrent running intents per authority (0 = unlimited)
    pub max_concurrent: u32,
    /// Max fuel units per execution (0 = unlimited, future CESI metering)
    pub fuel_limit: u64,
    /// Max queue depth per authority (0 = unlimited)
    pub max_queue_depth: u32,
}

impl Default for SolvaQuota {
    fn default() -> Self {
        Self {
            max_concurrent:  16,
            fuel_limit:      100_000,
            max_queue_depth: 256,
        }
    }
}

// ─── KernelStatus ─────────────────────────────────────────────────────────────

/// Kernel health / telemetry snapshot (returned by GET /status).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KernelStatus {
    pub version:     &'static str,
    pub neps:        Vec<String>,
    pub mlb_height:  u64,
    pub queue_depth: usize,
    pub dispatched:  u64,
    pub errors:      u64,
}
