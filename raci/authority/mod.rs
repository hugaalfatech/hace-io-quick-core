pub trait RacAuthority {
    fn verify(&self, _pid: u32, _offset: u64) -> bool;
}