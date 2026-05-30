pub struct RuntimeAdapter;

impl RuntimeAdapter {
    pub fn execute(&self, _sio: &super::protocol::SIO) -> alloc::vec::Vec<u8> {
        vec![]
    }
}