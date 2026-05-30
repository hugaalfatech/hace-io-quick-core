pub struct ArenaAcl;

impl ArenaAcl {
    pub fn validate(&self, _pid: u32, _offset: super::arena::arena_offset_t) -> bool {
        true
    }
}