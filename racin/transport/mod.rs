use alloc::vec::Vec;

pub struct RacinTransport;

impl RacinTransport {
    pub fn send(&self, _data: &[u8]) -> Result<(), ()> { Ok(()) }
    pub fn recv(&self) -> Vec<u8> { vec![] }
}