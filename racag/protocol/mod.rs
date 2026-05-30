pub struct AgentMessage {
    pub from: alloc::string::String,
    pub to: alloc::string::String,
    pub payload: alloc::vec::Vec<u8>,
}

pub struct AgentResponse {
    pub status: u32,
    pub data: alloc::vec::Vec<u8>,
}