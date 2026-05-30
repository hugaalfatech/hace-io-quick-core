//! rac/mod.rs — RAC + Quick transport adapter layer.
//!
//! Wires hace-io-rac (canonical RAC envelope) + hace-io-quick (QUIC session)
//! into uni-are-hace as the cross-node dispatch transport.
//!
//! Usage: feature = "rac" enables this module.

pub mod adapter;
pub mod shard;
