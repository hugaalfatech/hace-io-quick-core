pub struct ArenaAllocator;

impl ArenaAllocator {
    pub fn allocate(&self, _size: usize) -> Option<super::arena::arena_offset_t> {
        None
    }
}