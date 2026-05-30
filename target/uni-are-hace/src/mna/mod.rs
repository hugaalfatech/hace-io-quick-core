//! mna/mod.rs — MNA (Multi-Node Authority) core layer.
//!
//! Layers:
//!   aggregator.rs — Multi-shard ZE proof aggregation (Merkle root via blake3)
//!   core.rs       — MnaCore: aggregation + ACM consensus + global MLB root

pub mod aggregator;
pub mod core;
