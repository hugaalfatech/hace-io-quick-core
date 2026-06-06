use alloc::string::String;
use alloc::vec::Vec;

pub struct RacexIntent {
    pub intent_id: String,
    pub target: String,
    pub payload: Vec<u8>,
}

pub struct RacexStream {
    pub id: u64,
}