pub trait RacArena {
    type Offset;

    fn allocate(&mut self, _size: usize) -> Option<Self::Offset>;
    fn resolve(&self, _offset: Self::Offset) -> *const u8;
}

pub type ArenaOffset = u64;