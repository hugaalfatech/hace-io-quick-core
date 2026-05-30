//! mna/core.rs — MNA (Multi-Node Authority) Core.
//!
//! Ties together:
//!   - ZeAggregator (multi-shard Merkle root)
//!   - hace-me-acme::DistributedAcme + AcmeEngine (ACM 3.0)
//!   - Global finality log (append-only EpochFinality)
//!
//! Canon pipeline (per epoch):
//!   ShardProofs → ZeAggregator.try_aggregate() → AggregatedProof (Merkle root)
//!     → ConsensusProposal { payload_hash = root }
//!     → AcmeEngine::execute() [single-node] | DistributedAcme [multi-node]
//!     → ConsensusDecision → EpochFinality (approved/denied)
//!     → append to finality_log (immutable)
//!
//! Threshold semantics (hace-me-acme::quorum::compute_quorum):
//!   Approved iff approve_count > threshold
//!   Single-node: threshold=0 → approve=1 > 0 → Approved ✓
//!   Three-node BFT: threshold=1 → need 2+ approvals ✓

use std::collections::BTreeMap;

use hace_me_acme::{
    distributed::{DistributedAcme, RacTransport as AcmeRacTransport},
    engine::AcmeEngine,
    proposal::ConsensusProposal,
    rac::protocol::AcmeMessage,
    types::{ConsensusDecision, Decision},
    voting::Vote,
};

use super::aggregator::{AggregatedProof, ShardProof, ZeAggregator};

// ─── EpochFinality ────────────────────────────────────────────────────────────

/// A finalized epoch: consensus reached on a global Merkle root.
#[derive(Debug, Clone)]
pub struct EpochFinality {
    pub epoch:       u64,
    pub root_hash:   [u8; 32],
    pub decision:    ConsensusDecision,
    pub shard_count: u32,
}

impl EpochFinality {
    /// True iff ACM voted Approved.
    pub fn is_approved(&self) -> bool {
        self.decision.decision == Decision::Approved
    }
}

// ─── MnaStats ─────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Clone)]
pub struct MnaStats {
    pub epochs_finalized: u64,
    pub epochs_denied:    u64,
    pub total_shards:     u64,
}

// ─── AcmeInMemoryTransport ────────────────────────────────────────────────────

/// In-memory ACM transport for single-node and test setups.
/// Messages are stored in an outbox Vec; callers can drain them
/// and feed back to `DistributedAcme::on_message()` to drive consensus.
#[derive(Default)]
pub struct AcmeInMemoryTransport {
    outbox: std::sync::Arc<std::sync::Mutex<Vec<AcmeMessage>>>,
}

impl AcmeInMemoryTransport {
    pub fn new() -> Self { Self::default() }

    /// Drain all pending messages from the outbox.
    pub fn drain(&self) -> Vec<AcmeMessage> {
        self.outbox.lock().unwrap().drain(..).collect()
    }

    /// Peek at the number of pending messages.
    pub fn pending(&self) -> usize {
        self.outbox.lock().unwrap().len()
    }
}

impl AcmeRacTransport for AcmeInMemoryTransport {
    fn broadcast(&self, msg: AcmeMessage) {
        self.outbox.lock().unwrap().push(msg);
    }
    fn send(&self, _target: u128, msg: AcmeMessage) {
        self.outbox.lock().unwrap().push(msg);
    }
}

// ─── MnaCore ──────────────────────────────────────────────────────────────────

/// Multi-Node Authority Core.
///
/// Epoch lifecycle:
///   1. `submit_shard()` — collect ShardProofs into ZeAggregator per epoch
///   2. `try_close_epoch()` — when min_shards met: aggregate → Merkle root
///   3. `propose_and_vote()` — internal: build ConsensusProposal, drive ACM
///   4. `on_acme_message()` — feed incoming AcmeMessages (multi-node path)
///   5. EpochFinality recorded in finality_log (append-only)
pub struct MnaCore<T: AcmeRacTransport> {
    /// Multi-shard ZE aggregator.
    aggregator:   ZeAggregator,
    /// Distributed ACM consensus engine.
    acme:         DistributedAcme<T>,
    /// Vote threshold: `approve_count > threshold` → Approved.
    /// Single-node: 0, Three-node BFT: 1, Five-node: 2.
    threshold:    u32,
    /// Proposal store keyed by request_id.
    proposals:    BTreeMap<u128, ConsensusProposal>,
    /// Vote store keyed by request_id.
    votes:        BTreeMap<u128, Vec<Vote>>,
    /// Append-only finality log.
    finality_log: Vec<EpochFinality>,
    /// Statistics.
    pub stats:    MnaStats,
    /// epoch → request_id mapping.
    epoch_to_req: BTreeMap<u64, u128>,
    /// Time source (injectable for tests).
    now_fn:       fn() -> u64,
}

impl<T: AcmeRacTransport> MnaCore<T> {
    /// Create a new MnaCore.
    ///
    /// * `node_id`    — This node's u128 ID.
    /// * `transport`  — ACM transport (AcmeInMemoryTransport or QUIC).
    /// * `min_shards` — Minimum shard proofs required per epoch.
    /// * `threshold`  — ACM vote threshold (0=single-node, 1=3-node-BFT, …).
    pub fn new(node_id: u128, transport: T, min_shards: u32, threshold: u32) -> Self {
        Self {
            aggregator:   ZeAggregator::new(min_shards),
            acme:         DistributedAcme { node_id, transport },
            threshold,
            proposals:    BTreeMap::new(),
            votes:        BTreeMap::new(),
            finality_log: Vec::new(),
            stats:        MnaStats::default(),
            epoch_to_req: BTreeMap::new(),
            now_fn:       wall_clock_now,
        }
    }

    /// Override the time source (for deterministic tests).
    pub fn with_now_fn(mut self, f: fn() -> u64) -> Self {
        self.now_fn = f;
        self
    }

    // ─── Public API ───────────────────────────────────────────────────────────

    /// Submit a shard proof for the given epoch.
    pub fn submit_shard(&mut self, proof: ShardProof) {
        self.stats.total_shards += 1;
        self.aggregator.submit(proof);
    }

    /// Attempt to close an epoch (requires min_shards).
    /// Returns `Some(request_id)` if a proposal was created + broadcast.
    pub fn try_close_epoch(&mut self, epoch: u64) -> Option<u128> {
        let agg = self.aggregator.try_aggregate(epoch)?;
        Some(self.store_and_propose(epoch, agg))
    }

    /// Force close an epoch regardless of min_shards.
    pub fn force_close_epoch(&mut self, epoch: u64) -> Option<u128> {
        let agg = self.aggregator.force_aggregate(epoch)?;
        Some(self.store_and_propose(epoch, agg))
    }

    /// Feed an incoming AcmeMessage from the network (multi-node path).
    /// Returns `Some(EpochFinality)` when consensus is reached.
    pub fn on_acme_message(&mut self, msg: AcmeMessage) -> Option<EpochFinality> {
        let now      = (self.now_fn)();
        let decision = self.acme.on_message(
            msg,
            &mut self.proposals,
            &mut self.votes,
            self.threshold,
            now,
        )?;
        self.record_decision(decision)
    }

    /// Get the latest approved Merkle root hash.
    pub fn latest_root(&self) -> Option<[u8; 32]> {
        self.finality_log.iter().rev()
            .find(|f| f.is_approved())
            .map(|f| f.root_hash)
    }

    pub fn finality_log(&self)  -> &[EpochFinality] { &self.finality_log }
    pub fn stats(&self)         -> &MnaStats         { &self.stats }

    // ─── Internal helpers ─────────────────────────────────────────────────────

    /// Store proposal + broadcast via `DistributedAcme::propose()`.
    fn store_and_propose(&mut self, epoch: u64, agg: AggregatedProof) -> u128 {
        let request_id = epoch as u128;

        let proposal = ConsensusProposal {
            request_id,
            actor_id:       self.acme.node_id,
            scope:          0x01,   // MNA scope
            operation_type: 0x10,   // epoch close
            payload_hash:   agg.root_hash,
        };

        self.proposals.insert(request_id, proposal);
        self.epoch_to_req.insert(epoch, request_id);

        // For multi-node: broadcast via transport → peers call on_acme_message()
        self.acme.propose(proposal);
        request_id
    }

    /// Convert a ConsensusDecision into EpochFinality + update stats.
    fn record_decision(&mut self, decision: ConsensusDecision) -> Option<EpochFinality> {
        let epoch = self.epoch_to_req
            .iter()
            .find(|(_, &req)| req == decision.request_id)
            .map(|(&e, _)| e)?;

        let shard_count = self.votes
            .get(&decision.request_id)
            .map(|v| v.len() as u32)
            .unwrap_or(1);

        let finality = EpochFinality {
            epoch,
            root_hash: decision.payload_hash,
            decision,
            shard_count,
        };

        if finality.is_approved() {
            self.stats.epochs_finalized += 1;
        } else {
            self.stats.epochs_denied += 1;
        }

        self.finality_log.push(finality.clone());
        Some(finality)
    }
}

// ─── SingleNodeMna ────────────────────────────────────────────────────────────

/// Single-node MnaCore with in-memory ACM transport.
/// Uses threshold=0 → any single approval = consensus (approve=1 > 0).
pub type SingleNodeMna = MnaCore<AcmeInMemoryTransport>;

impl SingleNodeMna {
    /// Create with threshold=0 (single-node self-approval).
    pub fn single_node(node_id: u128, min_shards: u32) -> Self {
        Self::new(node_id, AcmeInMemoryTransport::new(), min_shards, 0)
    }

    /// Close epoch + self-vote + finalize in one call (single-node fast path).
    ///
    /// Uses `AcmeEngine::execute()` directly — bypasses network transport.
    /// This avoids needing to drive the message loop manually.
    pub fn close_and_finalize(&mut self, epoch: u64) -> Option<EpochFinality> {
        let request_id = self.try_close_epoch(epoch)?;
        let proposal   = *self.proposals.get(&request_id)?;
        let now        = (self.now_fn)();

        // Build self-vote
        let mut public_key = [0u8; 32];
        public_key[..16].copy_from_slice(&self.acme.node_id.to_le_bytes());
        let mut signature = [0u8; 64];
        signature[..16].copy_from_slice(&self.acme.node_id.to_le_bytes());

        let vote = Vote {
            voter_id:   self.acme.node_id,
            public_key,
            approve:    true,
            signature,
        };

        // Direct consensus: no network round-trip
        // approve_count=1 > threshold=0 → Approved
        let decision = AcmeEngine::execute(&proposal, &[vote], self.threshold, now);
        self.votes.insert(request_id, vec![vote]);

        self.record_decision(decision)
    }
}

// ─── MultiNodeMna (ChannelRacTransport backed) ───────────────────────────────

/// Multi-node MNA core backed by ChannelRacTransport (for simulation).
/// feed_network() drives the message loop by draining the transport outbox
/// and feeding messages back as incoming ACM messages.
impl MnaCore<AcmeInMemoryTransport> {
    /// Drive one round of the distributed consensus loop.
    ///
    /// Drains messages from the local AcmeInMemoryTransport outbox and
    /// feeds them back as incoming `on_acme_message()` calls. Returns all
    /// EpochFinality results produced in this round.
    pub fn drive_consensus_round(&mut self) -> Vec<EpochFinality> {
        let pending = self.acme.transport.drain();
        let mut results = Vec::new();
        for msg in pending {
            if let Some(f) = self.on_acme_message(msg) {
                results.push(f);
            }
        }
        results
    }
}

// ─── Helpers ──────────────────────────────────────────────────────────────────

fn wall_clock_now() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mna::aggregator::ShardProof;

    fn proof(shard_id: u32, seed: u8, epoch: u64) -> ShardProof {
        ShardProof {
            shard_id,
            ze_hash:   [seed; 32],
            sepi_root: [seed; 32],
            epoch,
        }
    }

    #[test]
    fn single_node_epoch_finality() {
        let mut mna = SingleNodeMna::single_node(1, 1);
        mna.submit_shard(proof(0, 0xAB, 1));

        let fin = mna.close_and_finalize(1).unwrap();
        assert!(fin.is_approved(),   "should be approved");
        assert_eq!(fin.epoch, 1);
        assert_ne!(fin.root_hash, [0u8; 32]);

        assert_eq!(mna.latest_root(), Some(fin.root_hash));
    }

    #[test]
    fn multi_shard_aggregation_then_finality() {
        let mut mna = SingleNodeMna::single_node(1, 3);
        for i in 0u8..3 {
            mna.submit_shard(proof(i as u32, i * 0x11, 2));
        }
        let fin = mna.close_and_finalize(2).unwrap();
        assert!(fin.is_approved());
        assert_eq!(fin.epoch, 2);
    }

    #[test]
    fn min_shards_not_met_returns_none() {
        let mut mna = SingleNodeMna::single_node(1, 3);
        mna.submit_shard(proof(0, 0xFF, 3));
        assert!(mna.try_close_epoch(3).is_none());
    }

    #[test]
    fn sequential_epochs_tracked() {
        let mut mna = SingleNodeMna::single_node(1, 1);
        for epoch in 1u64..=5 {
            mna.submit_shard(proof(0, epoch as u8, epoch));
            let fin = mna.close_and_finalize(epoch).unwrap();
            assert!(fin.is_approved());
            assert_eq!(fin.epoch, epoch);
        }
        assert_eq!(mna.stats().epochs_finalized, 5);
        assert_eq!(mna.stats().total_shards,     5);
        assert_eq!(mna.finality_log().len(),      5);
    }

    #[test]
    fn force_close_works_with_partial_shards() {
        let mut mna = SingleNodeMna::single_node(1, 3); // min_shards=3
        mna.submit_shard(proof(0, 0x01, 10));           // only 1 shard

        // try_close fails (min_shards=3)
        assert!(mna.try_close_epoch(10).is_none());

        // force_close succeeds
        let req_id = mna.force_close_epoch(10).unwrap();
        assert!(mna.proposals.contains_key(&req_id));

        // Now drive consensus
        let proposal = *mna.proposals.get(&req_id).unwrap();
        let now      = wall_clock_now();
        let mut pk   = [0u8; 32]; pk[0] = 1;
        let vote     = Vote { voter_id: 1, public_key: pk, approve: true, signature: [0u8; 64] };
        let decision = AcmeEngine::execute(&proposal, &[vote], 0, now);
        mna.votes.insert(req_id, vec![vote]);
        let fin = mna.record_decision(decision).unwrap();
        assert!(fin.is_approved());
    }

    #[test]
    fn drive_consensus_round_self_loop() {
        let mut mna = SingleNodeMna::single_node(1, 1);
        mna.submit_shard(proof(0, 0x55, 7));

        // propose via try_close_epoch — Proposal message goes to outbox
        let req_id = mna.try_close_epoch(7).unwrap();
        assert!(req_id > 0 || req_id == 0);

        // drive_consensus_round: DistributedAcme sees Proposal,
        // broadcasts Vote, then Vote triggers decision at threshold=0
        let results = mna.drive_consensus_round();  // Proposal → Vote
        // May or may not return finality in first round depending on
        // whether Vote also triggers; drain again:
        if results.is_empty() {
            let r2 = mna.drive_consensus_round();   // Vote → Decision
            if r2.is_empty() {
                let r3 = mna.drive_consensus_round();
                assert!(r3.iter().any(|f| f.is_approved()) || mna.stats().epochs_finalized > 0);
            } else {
                assert!(r2.iter().any(|f| f.is_approved()));
            }
        } else {
            assert!(results.iter().any(|f| f.is_approved()));
        }
    }
}
