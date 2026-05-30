use crate::rax::token::CancelToken;

pub struct RaxContext {
    pub stream_id: u64,
    pub priority: u8,
    pub cancel: CancelToken,
    pub lineage: Option<u64>, // Parent lineage ID
}

impl RaxContext {
    pub fn new(stream_id: u64) -> Self {
        Self {
            stream_id,
            priority: 5,
            cancel: CancelToken::new(),
            lineage: None,
        }
    }
}