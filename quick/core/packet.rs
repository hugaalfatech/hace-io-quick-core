#[derive(Debug, Clone)]
pub struct Packet {
    pub bytes: Vec<u8>,
}

impl Packet {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }
}