use alloc::string::String;

pub struct SemanticGateway {
    pub endpoint: String,
}

impl SemanticGateway {
    pub fn new(endpoint: String) -> Self {
        Self { endpoint }
    }
}