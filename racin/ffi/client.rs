use crate::protocol::SIO;

pub struct RacinFfiClient {
    #[cfg(feature = "std")]
    arena_base: *const u8,
}

impl RacinFfiClient {
    pub fn new() -> Self {
        Self {
            #[cfg(feature = "std")]
            arena_base: std::ptr::null(),
        }
    }

    pub fn execute(&self, _sio: SIO) -> alloc::vec::Vec<u8> {
        vec![]
    }
}