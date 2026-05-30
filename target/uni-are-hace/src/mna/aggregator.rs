//! mna/aggregator.rs — Multi-shard ZE proof aggregator.
//!
//! Canon: N shards → N ShardProofs → 1 Merkle root (blake3).
//!
//! Design:
//!   - ShardProof { shard_id, ze_hash, sepi_root, epoch }
//!   - ZeAggregator: BTreeMap<epoch, BTreeMap<shard_id, ShardProof>>
//!   - Merkle root: binary tree fold over sorted sepi_root leaves (blake3)
//!
//! Task 3 (sepi_root):
//!   ShardProof::from_execution() computes sepi_root using the same formula
//!   as rr-fem-zes::sepi::build_state_execution_proof():
//!     material = "zes-sepi-v1" || slot_le16 || ze_hash || output_hash || zeros*3
//!     sepi_root = blake3(material)
//!   This keeps aggregation consistent with ZES conventions without importing it.

use std::collections::BTreeMap;

// ─── ShardProof ───────────────────────────────────────────────────────────────

/// Proof from one shard's local execution epoch.
///
/// Produced by: haceto.dispatch() → ZE hash → ShardProof::from_execution().
#[derive(Debug, Clone)]
pub struct ShardProof {
    /// Shard ID that produced this proof.
    pub shard_id:  u32,
    /// ZE hash from haceto (SHA-256 of ZeProof trace, hex string parsed to bytes).
    pub ze_hash:   [u8; 32],
    /// SEPI root — blake3 of sepi material (matches rr-fem-zes conventions).
    /// Use `from_execution()` to compute this from a real ZE hash + output hash.
    pub sepi_root: [u8; 32],
    /// Epoch number (monotonic per node).
    pub epoch:     u64,
}

impl ShardProof {
    /// Create from a real haceto dispatch result.
    ///
    /// * `shard_id`    — Shard that executed this intent.
    /// * `ze_hash_hex` — ze_hash string from `AreResult` (hex SHA-256).
    /// * `output`      — Raw output bytes from the dispatch result.
    /// * `epoch`       — Current epoch number.
    ///
    /// Computes `ze_hash` by parsing the hex string, then derives `sepi_root`
    /// using the ZES sepi formula (Task 3).
    pub fn from_execution(
        shard_id:    u32,
        ze_hash_hex: &str,
        output:      &[u8],
        epoch:       u64,
    ) -> Self {
        let ze_hash   = parse_ze_hex(ze_hash_hex);
        let out_hash  = *blake3::hash(output).as_bytes();
        let sepi_root = compute_sepi_root_internal(&ze_hash, &out_hash);
        Self { shard_id, ze_hash, sepi_root, epoch }
    }

    /// Create from raw bytes (for tests or when sepi_root is already known).
    pub fn from_raw(shard_id: u32, ze_hash: [u8; 32], sepi_root: [u8; 32], epoch: u64) -> Self {
        Self { shard_id, ze_hash, sepi_root, epoch }
    }

    /// Create a minimal proof from a ze_hash hex string (sepi_root = ze_hash).
    /// Use when output bytes are not available (fire-and-forget path).
    pub fn from_ze_hash_str(shard_id: u32, ze_hash_hex: &str, epoch: u64) -> Self {
        let ze_hash = parse_ze_hex(ze_hash_hex);
        Self { shard_id, ze_hash, sepi_root: ze_hash, epoch }
    }
}

// ─── AggregatedProof ──────────────────────────────────────────────────────────

/// Result of aggregating N shard proofs for one epoch.
#[derive(Debug, Clone)]
pub struct AggregatedProof {
    /// Merkle root of all sepi_root leaves (sorted by shard_id, blake3).
    pub root_hash:   [u8; 32],
    /// Epoch this aggregation covers.
    pub epoch:       u64,
    /// Number of shards aggregated.
    pub shard_count: u32,
    /// Ordered sepi_root leaves (shard_id ascending via BTreeMap).
    pub leaves:      Vec<[u8; 32]>,
}

impl AggregatedProof {
    /// Self-verify: recompute root from leaves and compare.
    pub fn verify(&self) -> bool {
        compute_merkle_root(&self.leaves) == self.root_hash
    }
}

// ─── ZeAggregator ────────────────────────────────────────────────────────────

/// Multi-shard ZE proof aggregator.
///
/// Collects `ShardProof` per epoch (indexed by epoch → shard_id).
/// BTreeMap guarantees deterministic ordering for Merkle computation.
pub struct ZeAggregator {
    /// Buffer: epoch → shard_id → ShardProof.
    buffer:     BTreeMap<u64, BTreeMap<u32, ShardProof>>,
    /// Minimum shards before aggregation is permitted.
    min_shards: u32,
}

impl ZeAggregator {
    pub fn new(min_shards: u32) -> Self {
        Self {
            buffer:     BTreeMap::new(),
            min_shards: min_shards.max(1),
        }
    }

    /// Submit a proof. Duplicate shard_id per epoch overwrites previous.
    pub fn submit(&mut self, proof: ShardProof) {
        self.buffer
            .entry(proof.epoch)
            .or_default()
            .insert(proof.shard_id, proof);
    }

    /// Aggregate proofs for `epoch` if `min_shards` are met.
    /// Removes the epoch from the buffer on success.
    pub fn try_aggregate(&mut self, epoch: u64) -> Option<AggregatedProof> {
        if self.buffer.get(&epoch)?.len() < self.min_shards as usize {
            return None;
        }
        self.do_aggregate(epoch)
    }

    /// Force aggregate regardless of min_shards.
    pub fn force_aggregate(&mut self, epoch: u64) -> Option<AggregatedProof> {
        self.do_aggregate(epoch)
    }

    pub fn buffered_epoch_count(&self) -> usize { self.buffer.len() }

    pub fn buffered_shards_for_epoch(&self, epoch: u64) -> usize {
        self.buffer.get(&epoch).map(|m| m.len()).unwrap_or(0)
    }

    // ─── Internal ─────────────────────────────────────────────────────────────

    fn do_aggregate(&mut self, epoch: u64) -> Option<AggregatedProof> {
        let epoch_map = self.buffer.remove(&epoch)?;
        if epoch_map.is_empty() { return None; }

        // BTreeMap is sorted by shard_id — deterministic leaf ordering
        let leaves: Vec<[u8; 32]> = epoch_map.values().map(|p| p.sepi_root).collect();
        let root_hash   = compute_merkle_root(&leaves);
        let shard_count = leaves.len() as u32;

        Some(AggregatedProof { root_hash, epoch, shard_count, leaves })
    }
}

// ─── Merkle root (blake3, deterministic) ─────────────────────────────────────

/// Compute a deterministic Merkle root over leaves using blake3.
///
/// Algorithm: binary tree fold (standard balanced Merkle).
///   - Single leaf: root = leaf itself.
///   - Odd count: duplicate last leaf.
///   - All intermediate hashes: blake3(left_32 || right_32).
///
/// Same convention used by rr-fem-zes Merkle trees.
pub fn compute_merkle_root(leaves: &[[u8; 32]]) -> [u8; 32] {
    match leaves.len() {
        0 => [0u8; 32],
        1 => leaves[0],
        _ => {
            let mut current = leaves.to_vec();
            while current.len() > 1 {
                let mut next = Vec::with_capacity((current.len() + 1) / 2);
                let mut i    = 0;
                while i < current.len() {
                    let left  = current[i];
                    let right = if i + 1 < current.len() { current[i + 1] } else { current[i] };
                    next.push(hash_pair(left, right));
                    i += 2;
                }
                current = next;
            }
            current[0]
        }
    }
}

// ─── SEPI root computation (Task 3) ──────────────────────────────────────────

/// Compute sepi_root matching rr-fem-zes::sepi formula.
///
/// material = b"zes-sepi-v1" || slot_le16 || input_root(ze_hash)
///          || output_root(output_hash) || state_root(zeros)
///          || journal_root(zeros) || dim_hash(zeros)
/// sepi_root = blake3(material)
///
/// Slot 0xE001 = ZESlot::CompositeTransaction (general execution).
/// state_root / journal_root / dim_hash are zeroed until full DIM wiring.
pub fn compute_sepi_root(ze_hash: &[u8; 32], output_hash: &[u8; 32]) -> [u8; 32] {
    compute_sepi_root_internal(ze_hash, output_hash)
}

fn compute_sepi_root_internal(ze_hash: &[u8; 32], output_hash: &[u8; 32]) -> [u8; 32] {
    const SLOT:   u16      = 0xE001;        // ZESlot::CompositeTransaction
    const PREFIX: &[u8]    = b"zes-sepi-v1";
    const ZEROS:  [u8; 32] = [0u8; 32];

    let mut m = Vec::with_capacity(PREFIX.len() + 2 + 32 * 5);
    m.extend_from_slice(PREFIX);
    m.extend_from_slice(&SLOT.to_le_bytes());
    m.extend_from_slice(ze_hash);     // input_root
    m.extend_from_slice(output_hash); // output_root
    m.extend_from_slice(&ZEROS);      // state_root
    m.extend_from_slice(&ZEROS);      // journal_root
    m.extend_from_slice(&ZEROS);      // dim_hash

    *blake3::hash(&m).as_bytes()
}

// ─── Internal helpers ─────────────────────────────────────────────────────────

fn hash_pair(a: [u8; 32], b: [u8; 32]) -> [u8; 32] {
    let mut buf = [0u8; 64];
    buf[..32].copy_from_slice(&a);
    buf[32..].copy_from_slice(&b);
    *blake3::hash(&buf).as_bytes()
}

/// Parse a hex ZE hash string (e.g. haceto SHA-256 output) into 32 bytes.
/// Handles both "abc..." raw hex and "sha256:abc..." prefixed forms.
/// Pads with zeros if shorter than 64 hex chars.
fn parse_ze_hex(s: &str) -> [u8; 32] {
    let hex = s.trim_start_matches("sha256:");
    let mut out = [0u8; 32];
    let bytes: Vec<u8> = hex
        .as_bytes()
        .chunks(2)
        .take(32)
        .filter_map(|c| {
            std::str::from_utf8(c).ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
        })
        .collect();
    let n = bytes.len().min(32);
    out[..n].copy_from_slice(&bytes[..n]);
    out
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn proof(shard_id: u32, seed: u8, epoch: u64) -> ShardProof {
        ShardProof::from_raw(shard_id, [seed; 32], [seed; 32], epoch)
    }

    #[test]
    fn single_leaf_root_is_leaf() {
        let mut agg = ZeAggregator::new(1);
        agg.submit(proof(0, 0xAA, 1));
        let r = agg.try_aggregate(1).unwrap();
        assert_eq!(r.root_hash, [0xAA; 32]);
        assert!(r.verify());
    }

    #[test]
    fn multi_shard_root_deterministic() {
        let mut agg1 = ZeAggregator::new(3);
        let mut agg2 = ZeAggregator::new(3);
        for &s in &[0x11u8, 0x22, 0x33] {
            let sid = (s / 0x11 - 1) as u32;
            agg1.submit(proof(sid, s, 5));
            agg2.submit(proof(sid, s, 5));
        }
        let r1 = agg1.try_aggregate(5).unwrap();
        let r2 = agg2.try_aggregate(5).unwrap();
        assert_eq!(r1.root_hash, r2.root_hash);
        assert!(r1.verify());
    }

    #[test]
    fn min_shards_gate() {
        let mut agg = ZeAggregator::new(3);
        agg.submit(proof(0, 1, 2));
        agg.submit(proof(1, 2, 2));
        assert!(agg.try_aggregate(2).is_none());
        assert_eq!(agg.buffered_shards_for_epoch(2), 2);

        agg.submit(proof(2, 3, 2));
        assert!(agg.try_aggregate(2).is_some());
    }

    #[test]
    fn from_execution_sepi_deterministic() {
        let p1 = ShardProof::from_execution(0, "aabbccdd", b"output", 1);
        let p2 = ShardProof::from_execution(0, "aabbccdd", b"output", 1);
        assert_eq!(p1.sepi_root, p2.sepi_root);
        assert_ne!(p1.sepi_root, [0u8; 32]);
    }

    #[test]
    fn sepi_root_differs_from_ze_hash() {
        let ze   = [0x11u8; 32];
        let out  = [0x22u8; 32];
        let sepi = compute_sepi_root(&ze, &out);
        assert_ne!(sepi, ze);
        assert_ne!(sepi, out);
        // Deterministic
        assert_eq!(sepi, compute_sepi_root(&ze, &out));
    }

    #[test]
    fn force_aggregate_works_below_min() {
        let mut agg = ZeAggregator::new(5);
        agg.submit(proof(0, 0xFF, 99));
        let r = agg.force_aggregate(99).unwrap();
        assert_eq!(r.shard_count, 1);
        assert!(r.verify());
    }
}
