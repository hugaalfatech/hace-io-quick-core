#[cfg(feature = "std")]
use std::ptr;

pub type arena_offset_t = u64;

pub struct ArenaHeader {
    pub magic: u64,
    pub arena_size: u32,
    pub owner_pid: u32,
    pub segment_bitmap: u64,
}

pub struct SharedArena {
    header: ArenaHeader,
}

pub struct SioRef {
    pub segment_id: u64,
    pub offset: u32,
    pub len: u32,
}

impl SharedArena {
    pub fn create(size_bytes: usize) -> Self {
        Self {
            header: ArenaHeader {
                magic: 0x4141444543352020,
                arena_size: size_bytes as u32,
                owner_pid: 0,
                segment_bitmap: 0,
            },
        }
    }

    pub fn allocate(&mut self, _size_hint: usize) -> Option<arena_offset_t> {
        Some(0)
    }

    #[cfg(feature = "std")]
    pub fn resolve_offset(&self, base: *const u8, offset: arena_offset_t) -> *const u8 {
        unsafe { base.add(offset as usize) }
    }
}