pub struct ArenaAcl;

impl ArenaAcl {
    pub fn verify(&self, _pid: u32, _offset: u64) -> bool {
        true
    }
}