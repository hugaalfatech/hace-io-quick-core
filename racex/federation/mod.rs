pub struct FederationMesh;

impl FederationMesh {
    pub fn route(&self, _intent: &super::protocol::RacexIntent) -> alloc::vec::Vec<u8> {
        alloc::vec::Vec::new()
    }
}