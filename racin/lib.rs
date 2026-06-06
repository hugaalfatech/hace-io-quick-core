#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod core;
pub mod arena;
pub mod signal;
pub mod allocator;
pub mod lifecycle;
pub mod telemetry;
pub mod pressure;
pub mod protocol;
pub mod adapters;
pub mod security;
pub mod continuity;
pub mod platform;
pub mod ffi;

pub use core::{RacinCore, RacinConfig};
pub use arena::{SharedArena, ArenaHeader, arena_offset_t};
pub use signal::{SignalChannel, TokenRingBuffer, TokenEntry};
pub use protocol::{SIO, ExecutionIntent};