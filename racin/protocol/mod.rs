pub struct SIO {
    pub sio_id: u64,
    pub fan: alloc::string::String,
    pub intent: IntentType,
    pub profile: alloc::string::String,
    pub continuity_ref: u64,
    pub prompt_ref: u64,
    pub history_ref: u64,
    pub kv_cache_ref: u64,
    pub telemetry_ref: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentType {
    Generate,
    Embed,
    Classify,
}

pub struct ExecutionIntent {
    pub sio: SIO,
    pub payload: alloc::vec::Vec<u8>,
}