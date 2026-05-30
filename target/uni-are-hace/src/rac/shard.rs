//! rac/shard.rs — Deterministic shard selection + dynamic node coordination.
//!
//! Design:
//!   - `select_shard()` — deterministic FNV-1a 32-bit hash → shard_id
//!   - `ShardMap`      — static shard→node table (single-node / test)
//!   - `NodeCoordinator` trait — abstraction over node registry
//!   - `DynamicShardMap` — wraps a NodeCoordinator (e.g. comet-haria)
//!
//! Task 2: NodeCoordinator trait decouples ShardMap from comet-haria dep.
//! When `feature = "haria"` is enabled, bind `HariaCoordinator` which
//! delegates to `comet_haria::multi_node_coordinator::MultiNodeCoordinator`.
//!
//! Canon: EXECUTE ONCE, VERIFY EVERYWHERE.
//! The shard owner executes; other nodes verify ZE proof only.

use std::collections::HashMap;

// ─── ShardId ─────────────────────────────────────────────────────────────────

pub type ShardId = u32;
pub const DEFAULT_SHARD_COUNT: u32 = 1;

// ─── Deterministic shard selector ────────────────────────────────────────────

/// Compute `shard_id` from `fan` + `authority` (deterministic, no randomness).
///
/// Algorithm: FNV-1a 32-bit XOR of fan hash and authority hash.
/// Guarantees:
///   - Same (fan, authority) always maps to same shard.
///   - Different fans produce statistically uniform shard distribution.
pub fn select_shard(fan: &str, authority: &str, total_shards: u32) -> ShardId {
    let total = total_shards.max(1);
    let hash  = fnv1a_32(fan.as_bytes()) ^ fnv1a_32(authority.as_bytes());
    hash % total
}

/// FNV-1a 32-bit hash. Zero alloc, no_std compatible.
fn fnv1a_32(data: &[u8]) -> u32 {
    const OFFSET: u32 = 2_166_136_261;
    const PRIME:  u32 = 16_777_619;
    let mut hash = OFFSET;
    for &byte in data {
        hash ^= byte as u32;
        hash  = hash.wrapping_mul(PRIME);
    }
    hash
}

// ─── NodeCoordinator trait ────────────────────────────────────────────────────

/// Abstraction over a dynamic node registry.
///
/// Implemented by:
///   - `StaticCoordinator` — in-memory HashMap (tests, single-node)
///   - `HariaCoordinator`  — wraps comet-haria::MultiNodeCoordinator (feature=haria)
pub trait NodeCoordinator: Send + Sync {
    /// Resolve the owner node address for a given shard.
    /// Returns "local" if no assignment exists.
    fn resolve_node(&self, shard_id: ShardId) -> String;

    /// Register a shard → node mapping.
    fn register_shard(&mut self, shard_id: ShardId, node_addr: String);

    /// Total number of shards managed.
    fn total_shards(&self) -> u32;

    /// Is this shard owned by the local node?
    fn is_local(&self, shard_id: ShardId, local_node: &str) -> bool {
        self.resolve_node(shard_id) == local_node
    }
}

// ─── StaticCoordinator ────────────────────────────────────────────────────────

/// Simple HashMap-backed coordinator. Default for single-node + tests.
pub struct StaticCoordinator {
    map:          HashMap<ShardId, String>,
    total_shards: u32,
    local_node:   String,
}

impl StaticCoordinator {
    pub fn new_local(total_shards: u32) -> Self {
        let local_node = "local".to_string();
        let mut map    = HashMap::new();
        for i in 0..total_shards {
            map.insert(i, local_node.clone());
        }
        Self { map, total_shards, local_node }
    }

    pub fn local_node(&self) -> &str { &self.local_node }
}

impl NodeCoordinator for StaticCoordinator {
    fn resolve_node(&self, shard_id: ShardId) -> String {
        self.map.get(&shard_id).cloned().unwrap_or_else(|| self.local_node.clone())
    }

    fn register_shard(&mut self, shard_id: ShardId, node_addr: String) {
        self.map.insert(shard_id, node_addr);
    }

    fn total_shards(&self) -> u32 { self.total_shards }
}

// ─── HariaCoordinator stub ────────────────────────────────────────────────────

/// Coordinator backed by comet-haria::MultiNodeCoordinator.
/// Task 2: enabled when `feature = "haria"` is active.
///
/// In the current implementation, this mirrors `StaticCoordinator` but
/// exposes the same API surface ready for the comet-haria binding:
///
/// ```rust,ignore
/// // When feature=haria is active (next session):
/// use comet_haria::multi_node_coordinator::{MultiNodeCoordinator, NodeInfo};
///
/// impl HariaCoordinator {
///     pub fn from_haria(haria: &MultiNodeCoordinator, local: u64) -> Self {
///         let mut coord = HariaCoordinator::new(8, "local".into());
///         for shard_id in 0..8 {
///             if let Some(a) = haria.assignment(shard_id as u64) {
///                 coord.register_shard(shard_id, a.node_id.to_string());
///             }
///         }
///         coord
///     }
/// }
/// ```
pub struct HariaCoordinator {
    inner: StaticCoordinator,
}

impl HariaCoordinator {
    /// Create a new coordinator that initially routes all shards to local.
    pub fn new(total_shards: u32, local_node: String) -> Self {
        let mut inner = StaticCoordinator {
            map:          HashMap::new(),
            total_shards,
            local_node,
        };
        // Pre-populate all shards as local
        for i in 0..total_shards {
            let node = inner.local_node.clone();
            inner.map.insert(i, node);
        }
        Self { inner }
    }

    /// Sync shard assignments from a node registry.
    /// `assignments` = [(shard_id, node_addr)] from coordinator query.
    pub fn sync_assignments(&mut self, assignments: Vec<(ShardId, String)>) {
        for (shard_id, node_addr) in assignments {
            self.inner.map.insert(shard_id, node_addr);
        }
    }

    pub fn local_node(&self) -> &str { &self.inner.local_node }
}

impl NodeCoordinator for HariaCoordinator {
    fn resolve_node(&self, shard_id: ShardId) -> String {
        self.inner.resolve_node(shard_id)
    }
    fn register_shard(&mut self, shard_id: ShardId, node_addr: String) {
        self.inner.register_shard(shard_id, node_addr);
    }
    fn total_shards(&self) -> u32 { self.inner.total_shards() }
}

// ─── ShardMap (static, backward-compat) ──────────────────────────────────────

/// Legacy static shard map (kept for backward compatibility).
/// New code should prefer `DynamicShardMap<C: NodeCoordinator>`.
#[derive(Debug, Clone)]
pub struct ShardMap {
    map:          HashMap<ShardId, String>,
    local_node:   String,
    total_shards: u32,
}

impl ShardMap {
    pub fn new_local(total_shards: u32) -> Self {
        let local_node = "local".to_string();
        let mut map    = HashMap::new();
        for i in 0..total_shards {
            map.insert(i, local_node.clone());
        }
        Self { map, local_node, total_shards }
    }

    pub fn register(&mut self, shard_id: ShardId, node_addr: impl Into<String>) {
        self.map.insert(shard_id, node_addr.into());
    }

    pub fn resolve(&self, shard_id: ShardId) -> &str {
        self.map.get(&shard_id).map(|s| s.as_str()).unwrap_or("local")
    }

    pub fn is_local(&self, shard_id: ShardId) -> bool {
        self.resolve(shard_id) == self.local_node
    }

    pub fn total_shards(&self) -> u32 { self.total_shards }
    pub fn local_node(&self) -> &str  { &self.local_node }
}

// ─── DynamicShardMap ─────────────────────────────────────────────────────────

/// Dynamic shard map backed by a `NodeCoordinator`.
/// Use this for production multi-node setups.
pub struct DynamicShardMap<C: NodeCoordinator> {
    pub coordinator: C,
    pub local_node:  String,
}

impl<C: NodeCoordinator> DynamicShardMap<C> {
    pub fn new(coordinator: C, local_node: impl Into<String>) -> Self {
        Self { coordinator, local_node: local_node.into() }
    }

    pub fn resolve(&self, shard_id: ShardId) -> String {
        self.coordinator.resolve_node(shard_id)
    }

    pub fn is_local(&self, shard_id: ShardId) -> bool {
        self.coordinator.is_local(shard_id, &self.local_node)
    }

    pub fn total_shards(&self) -> u32 { self.coordinator.total_shards() }
}

// ─── Builder helpers ──────────────────────────────────────────────────────────

/// Build a single-node DynamicShardMap (all shards local).
pub fn local_dynamic_map(total_shards: u32) -> DynamicShardMap<StaticCoordinator> {
    DynamicShardMap::new(
        StaticCoordinator::new_local(total_shards),
        "local",
    )
}

/// Build a multi-node DynamicShardMap backed by HariaCoordinator.
/// Call `sync_assignments()` after construction with real node data.
pub fn haria_dynamic_map(
    total_shards: u32,
    local_node:   impl Into<String>,
) -> DynamicShardMap<HariaCoordinator> {
    let local = local_node.into();
    DynamicShardMap::new(
        HariaCoordinator::new(total_shards, local.clone()),
        local,
    )
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shard_select_deterministic() {
        let a = select_shard("echo", "HI://Sodina", 8);
        let b = select_shard("echo", "HI://Sodina", 8);
        assert_eq!(a, b);
        assert!(a < 8);
    }

    #[test]
    fn static_coordinator_all_local() {
        let coord = StaticCoordinator::new_local(4);
        for i in 0..4u32 {
            assert_eq!(coord.resolve_node(i), "local");
            assert!(coord.is_local(i, "local"));
        }
    }

    #[test]
    fn haria_coordinator_sync() {
        let mut coord = HariaCoordinator::new(4, "node-0".to_string());
        // Initially all local
        assert_eq!(coord.resolve_node(0), "node-0");

        // Sync assignments from "haria" (simulated)
        coord.sync_assignments(vec![(1, "node-1".to_string()), (2, "node-2".to_string())]);

        assert_eq!(coord.resolve_node(0), "node-0");  // still local
        assert_eq!(coord.resolve_node(1), "node-1");  // reassigned
        assert_eq!(coord.resolve_node(2), "node-2");  // reassigned
        assert!(!coord.is_local(1, "node-0"));
    }

    #[test]
    fn dynamic_shard_map_local() {
        let map = local_dynamic_map(4);
        for i in 0..4u32 {
            assert!(map.is_local(i));
        }
    }

    #[test]
    fn dynamic_shard_map_multi_node() {
        let mut map = haria_dynamic_map(4, "node-0");
        map.coordinator.sync_assignments(vec![
            (2, "node-1".to_string()),
            (3, "node-2".to_string()),
        ]);
        assert!(map.is_local(0));
        assert!(map.is_local(1));
        assert!(!map.is_local(2));
        assert!(!map.is_local(3));
    }
}
