pub struct SemanticGateway;

impl SemanticGateway {
    pub fn translate(&self, _json: &str) -> super::protocol::RacexIntent {
        super::protocol::RacexIntent {
            fan: alloc::string::String::new(),
            payload: alloc::vec::Vec::new(),
        }
    }
}