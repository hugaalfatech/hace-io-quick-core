//! uni-are-hace v0.1.0 â€” ARE Execution Target (Multi-intent + MNA)
//!
//! Canon pipeline (local):
//!   HTTP â†’ bridge â†’ Intent â†’ Scheduler (priority) â†’ Orchestrator
//!         â†’ haceto::dispatch â†’ NEP â†’ ZE â†’ MLB
//!
//! Canon pipeline (multi-node):
//!   ShardProofs â†’ ZeAggregator (Merkle) â†’ ACM consensus â†’ EpochFinality

pub mod core;
pub mod fabric;
pub mod bridge;
pub mod kernel;
pub mod types;
pub mod rac;
pub mod mna;

// â”€â”€â”€ Primary re-exports â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
pub use kernel::UniAreHace;
pub use types::{AreIntent, AreResult, ScheduledIntent, SolvaQuota, KernelStatus};
pub use core::orch::Orchestrator;
pub use fabric::solva::Solva;
pub use fabric::gateway::Gateway;

// â”€â”€â”€ MNA re-exports â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
pub use mna::aggregator::{
    AggregatedProof,
    ShardProof,
    ZeAggregator,
    compute_merkle_root,
    // canonical sepi_root formula (rr-fem-zes compatible)
    compute_sepi_root,
};
pub use mna::core::{
    AcmeInMemoryTransport,
    EpochFinality,
    MnaCore,
    MnaStats,
    SingleNodeMna,
};

// â”€â”€â”€ RAC re-exports â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
pub use rac::shard::{
    select_shard,
    haria_dynamic_map,
    local_dynamic_map,
    ShardId,
    ShardMap,
    DynamicShardMap,
    HariaCoordinator,
    NodeCoordinator,
    StaticCoordinator,
};
pub use rac::adapter::{
    RacAdapter,
    RacPacket,
    RacTransport,
    RacError,
    ChannelRacTransport,
    InMemoryRacTransport,
    // ZE hash helpers (blake3 â€” matches rr-fem-zes conventions)
    compute_ze_hash,
    verify_ze_hash,
    // sepi_root from adapter (same formula as mna::aggregator::compute_sepi_root,
    // exposed with a distinct name to avoid ambiguity in wildcard imports)
    compute_sepi_root as adapter_sepi_root,
};
