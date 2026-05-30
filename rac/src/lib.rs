#![no_std]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod loader;
pub mod uri;
pub mod ffi;
pub mod route;
pub mod watch;
pub mod canon;

pub use loader::{drain_alr_log, execute_envelope, execute_envelope_with_shared, RacError};
pub use watch::start_route_watcher;
pub use canon::{CANON_SCOPE as RACIN_CANON_SCOPE, RAC_LAYER as RACIN_LAYER};
