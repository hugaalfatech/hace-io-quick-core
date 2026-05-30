pub struct AgentGateway {
    agents: alloc::collections::BTreeMap<alloc::string::String, AgentInfo>,
}

pub struct AgentInfo {
    pub address: alloc::string::String,
    pub capabilities: alloc::vec::Vec<alloc::string::String>,
}

impl AgentGateway {
    pub fn register(&mut self, _id: &str, _info: AgentInfo) {}

    pub fn discover(&self, _capability: &str) -> Option<AgentInfo> {
        None
    }
}