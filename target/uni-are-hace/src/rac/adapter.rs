//! rac/adapter.rs — Cross-node dispatch adapter + transport implementations.
//!
//! Task 3: ZE verify uses blake3 matching rr-fem-zes sepi conventions.
//! Task 4: `ChannelRacTransport` — tokio mpsc backed multi-node simulation.
//!
//! Transport hierarchy:
//!   RacTransport (trait)
//!     ├── InMemoryRacTransport  — single shared Vec<RacPacket> (single-node)
//!     ├── ChannelRacTransport   — tokio mpsc channels (multi-node simulation)
//!     └── QuickRacTransport     — QUIC sessions (future, feature=quick)
//!
//! CANON: Transport layer is BYTES ONLY — never deserializes inside transport.
//! Deserialization happens in the orchestrator layer above.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::rac::shard::{select_shard, ShardMap};
use crate::types::AreIntent;

// ─── RacPacket ────────────────────────────────────────────────────────────────

/// Canonical packet exchanged between ARE nodes.
/// Designed to be forward-compatible with hace-io-rac::RacEnvelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RacPacket {
    /// Monotonic execution ID (per source node).
    pub execution_id: u64,
    /// Target shard ID.
    pub shard_id:     u32,
    /// FAN to execute.
    pub fan:          String,
    /// Authority of the originating caller.
    pub authority:    String,
    /// Payload bytes (raw).
    pub payload:      Vec<u8>,
    /// ZE proof hash — present in response packets (32 bytes, blake3).
    pub ze_hash:      Option<[u8; 32]>,
    /// Execution result bytes — present in response packets.
    pub result:       Option<Vec<u8>>,
    /// Source node identifier.
    pub source_node:  String,
    /// ARA authorization mask (0b11 = Raci, 0b111 = Racin).
    pub ara_mask:     u8,
}

// ─── RacTransport trait ───────────────────────────────────────────────────────

/// Abstract transport for cross-node RacPacket exchange.
///
/// **CANON**: Transport operates on raw `RacPacket` values only.
/// Never deserialize intent fields inside transport implementations.
pub trait RacTransport: Send + Sync {
    fn send(&self, node_addr: &str, packet: RacPacket) -> Result<(), RacError>;
    fn try_recv(&self) -> Option<RacPacket>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RacError {
    SendFailed,
    SerializationFailed,
    NodeUnreachable,
    ChannelClosed,
}

// ─── InMemoryRacTransport ─────────────────────────────────────────────────────

/// Single shared outbox — for single-node tests.
pub struct InMemoryRacTransport {
    outbox: Arc<Mutex<Vec<RacPacket>>>,
}

impl InMemoryRacTransport {
    /// Create with external outbox handle (for inspection in tests).
    pub fn new() -> (Self, Arc<Mutex<Vec<RacPacket>>>) {
        let outbox = Arc::new(Mutex::new(Vec::new()));
        (Self { outbox: outbox.clone() }, outbox)
    }
}

impl Default for InMemoryRacTransport {
    fn default() -> Self { Self { outbox: Arc::new(Mutex::new(Vec::new())) } }
}

impl RacTransport for InMemoryRacTransport {
    fn send(&self, _node_addr: &str, packet: RacPacket) -> Result<(), RacError> {
        self.outbox.lock().unwrap().push(packet);
        Ok(())
    }

    fn try_recv(&self) -> Option<RacPacket> {
        self.outbox.lock().unwrap().pop()
    }
}

// ─── ChannelRacTransport ─────────────────────────────────────────────────────

/// Task 4: Multi-node simulation transport using tokio mpsc channels.
///
/// Each `ChannelRacTransport` instance represents one node's endpoint.
/// Packets sent to a `node_addr` are routed to the matching `rx` side.
///
/// Usage (two-node setup):
/// ```rust,ignore
/// let (node_a, rx_a) = ChannelRacTransport::pair("node-a");
/// let (node_b, rx_b) = ChannelRacTransport::pair("node-b");
/// node_a.add_peer("node-b", node_b.tx.clone());
/// node_b.add_peer("node-a", node_a.tx.clone());
/// ```
pub struct ChannelRacTransport {
    /// This node's identifier.
    pub node_id: String,
    /// Sender half of this node's inbox.
    pub tx:      mpsc::UnboundedSender<RacPacket>,
    /// Receiver half of this node's inbox (wrapped for interior mutability).
    rx:          Arc<Mutex<mpsc::UnboundedReceiver<RacPacket>>>,
    /// Peer → sender map (routes outgoing packets).
    peers:       Arc<Mutex<std::collections::HashMap<String, mpsc::UnboundedSender<RacPacket>>>>,
}

impl ChannelRacTransport {
    /// Create a single-node endpoint. Returns (transport, inbox_rx).
    pub fn new(node_id: impl Into<String>) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            node_id: node_id.into(),
            tx,
            rx:    Arc::new(Mutex::new(rx)),
            peers: Arc::new(Mutex::new(std::collections::HashMap::new())),
        }
    }

    /// Register a peer's sender so we can route packets to them.
    pub fn add_peer(&self, node_addr: impl Into<String>, peer_tx: mpsc::UnboundedSender<RacPacket>) {
        self.peers.lock().unwrap().insert(node_addr.into(), peer_tx);
    }

    /// Create a linked pair of node transports (convenience for tests).
    pub fn linked_pair(
        id_a: impl Into<String>,
        id_b: impl Into<String>,
    ) -> (Self, Self) {
        let a = Self::new(id_a);
        let b = Self::new(id_b);
        a.add_peer(b.node_id.clone(), b.tx.clone());
        b.add_peer(a.node_id.clone(), a.tx.clone());
        (a, b)
    }
}

impl RacTransport for ChannelRacTransport {
    fn send(&self, node_addr: &str, packet: RacPacket) -> Result<(), RacError> {
        let peers = self.peers.lock().unwrap();
        match peers.get(node_addr) {
            Some(tx) => tx.send(packet).map_err(|_| RacError::ChannelClosed),
            None     => Err(RacError::NodeUnreachable),
        }
    }

    fn try_recv(&self) -> Option<RacPacket> {
        self.rx.lock().unwrap().try_recv().ok()
    }
}

// ─── ZE proof helpers ─────────────────────────────────────────────────────────

/// Task 3: Compute ZE hash using blake3 (matches rr-fem-zes sepi conventions).
pub fn compute_ze_hash(output: &[u8]) -> [u8; 32] {
    *blake3::hash(output).as_bytes()
}

/// Task 3: Compute SEPI root matching rr-fem-zes::sepi::build_state_execution_proof().
///
/// Formula (from sepi.rs):
///   material = b"zes-sepi-v1" || slot_le16 || input_root || output_root
///              || state_root || journal_root || dim_hash
///   sepi_root = blake3(material)
///
/// Here: input_root=ze_hash, output_root=output_hash, slot=0xE001 (CompositeTransaction).
pub fn compute_sepi_root(ze_hash: &[u8; 32], output_hash: &[u8; 32]) -> [u8; 32] {
    const SLOT: u16        = 0xE001;   // ZESlot::CompositeTransaction
    const PREFIX: &[u8]    = b"zes-sepi-v1";
    const ZEROS: [u8; 32]  = [0u8; 32]; // state_root + journal_root + dim_hash (placeholders)

    let mut material = Vec::with_capacity(PREFIX.len() + 2 + 32 * 5);
    material.extend_from_slice(PREFIX);
    material.extend_from_slice(&SLOT.to_le_bytes());
    material.extend_from_slice(ze_hash);      // input_root
    material.extend_from_slice(output_hash);  // output_root
    material.extend_from_slice(&ZEROS);       // state_root
    material.extend_from_slice(&ZEROS);       // journal_root
    material.extend_from_slice(&ZEROS);       // dim_hash

    *blake3::hash(&material).as_bytes()
}

/// Verify a ZE hash received from a remote node (blake3 of output).
pub fn verify_ze_hash(output: &[u8], ze_hash: &[u8; 32]) -> bool {
    &compute_ze_hash(output) == ze_hash
}

// ─── RacAdapter ───────────────────────────────────────────────────────────────

/// Cross-node dispatch adapter.
///
/// Routes intents: local (fast path via haceto) or remote (via RacTransport).
pub struct RacAdapter<T: RacTransport> {
    pub transport: T,
    pub shard_map: ShardMap,
    pub node_id:   String,
    exec_seq:      Arc<std::sync::atomic::AtomicU64>,
}

impl<T: RacTransport> RacAdapter<T> {
    pub fn new(transport: T, shard_map: ShardMap, node_id: impl Into<String>) -> Self {
        Self {
            transport,
            shard_map,
            node_id: node_id.into(),
            exec_seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }

    /// Decide routing: returns (is_local, shard_id, node_addr).
    pub fn route(&self, intent: &AreIntent) -> (bool, u32, String) {
        let shard_id  = select_shard(&intent.fan, &intent.authority, self.shard_map.total_shards());
        let node_addr = self.shard_map.resolve(shard_id).to_string();
        let is_local  = self.shard_map.is_local(shard_id);
        (is_local, shard_id, node_addr)
    }

    /// Send intent to remote node as a RacPacket.
    pub fn send_remote(&self, intent: &AreIntent, shard_id: u32, node_addr: &str) -> Result<(), RacError> {
        let seq = self.exec_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let packet = RacPacket {
            execution_id: seq,
            shard_id,
            fan:          intent.fan.clone(),
            authority:    intent.authority.clone(),
            payload:      intent.data.as_bytes().to_vec(),
            ze_hash:      None,
            result:       None,
            source_node:  self.node_id.clone(),
            ara_mask:     0b11,
        };
        self.transport.send(node_addr, packet)
    }

    /// Receive + verify a ZE proof response from a remote node.
    /// Returns `Some((packet, is_valid))`.
    pub fn recv_verify(&self) -> Option<(RacPacket, bool)> {
        let pkt   = self.transport.try_recv()?;
        let valid = match (pkt.ze_hash, pkt.result.as_deref()) {
            (Some(ze), Some(result)) => verify_ze_hash(result, &ze),
            _ => false,
        };
        Some((pkt, valid))
    }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rac::shard::ShardMap;
    use crate::types::AreIntent;

    fn test_intent(fan: &str) -> AreIntent {
        AreIntent {
            fan:          fan.to_string(),
            data:         "test".to_string(),
            authority:    "HI://Sodina".to_string(),
            priority:     10,
            timestamp_ms: 0,
        }
    }

    // ── Task 1: route on single shard ──────────────────────────────────────

    #[test]
    fn route_local_single_shard() {
        let transport = InMemoryRacTransport::default();
        let shard_map = ShardMap::new_local(1);
        let adapter   = RacAdapter::new(transport, shard_map, "local");

        let (is_local, shard_id, _) = adapter.route(&test_intent("echo"));
        assert!(is_local);
        assert_eq!(shard_id, 0);
    }

    // ── Task 3: ZE verify roundtrip ────────────────────────────────────────

    #[test]
    fn ze_verify_roundtrip() {
        let output  = b"hello ARE output";
        let ze_hash = compute_ze_hash(output);
        assert!(verify_ze_hash(output, &ze_hash));

        let tampered = b"tampered";
        assert!(!verify_ze_hash(tampered, &ze_hash));
    }

    #[test]
    fn sepi_root_deterministic() {
        let ze   = [0x11u8; 32];
        let out  = [0x22u8; 32];
        let r1   = compute_sepi_root(&ze, &out);
        let r2   = compute_sepi_root(&ze, &out);
        assert_eq!(r1, r2);
        assert_ne!(r1, [0u8; 32]);
    }

    // ── Task 4: ChannelRacTransport two-node simulation ────────────────────

    #[test]
    fn channel_transport_linked_pair() {
        let (node_a, node_b) = ChannelRacTransport::linked_pair("a", "b");

        let packet = RacPacket {
            execution_id: 1,
            shard_id:     0,
            fan:          "echo".into(),
            authority:    "HI://Sodina".into(),
            payload:      b"hello".to_vec(),
            ze_hash:      None,
            result:       None,
            source_node:  "a".into(),
            ara_mask:     0b11,
        };

        // A → B
        node_a.send("b", packet.clone()).unwrap();
        let recv = node_b.try_recv().unwrap();
        assert_eq!(recv.fan, "echo");

        // B → A
        node_b.send("a", packet).unwrap();
        let recv = node_a.try_recv().unwrap();
        assert_eq!(recv.source_node, "a");  // original source preserved
    }

    #[test]
    fn channel_transport_unknown_peer_fails() {
        let node = ChannelRacTransport::new("orphan");
        let packet = RacPacket {
            execution_id: 0, shard_id: 0, fan: "echo".into(),
            authority: "HI://x".into(), payload: vec![],
            ze_hash: None, result: None, source_node: "orphan".into(), ara_mask: 0,
        };
        assert_eq!(node.send("ghost", packet), Err(RacError::NodeUnreachable));
    }
}
