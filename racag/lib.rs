#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod agent;
pub mod protocol;

pub use agent::AgentGateway;
pub use protocol::AgentMessage;