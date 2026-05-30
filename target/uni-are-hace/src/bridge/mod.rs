//! bridge/mod.rs — Bridge sub-modules

pub mod http;

// RAC bridge stub (wire hace-io-rac when feature=rac is enabled)
#[cfg(feature = "rac")]
pub mod rac;
