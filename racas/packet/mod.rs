use alloc::string::String;
use alloc::vec::Vec;

pub struct RacasPacket {
    pub packet_id: String,
    pub spm_port: u16,
    pub sender: String,
    pub action: super::action::RacasAction,
    pub biometric_proof: Option<super::biometric::BiometricProof>,
    pub signature: Vec<u8>,
    pub dim_snapshot: String,
    pub nonce: u64,
    pub timestamp: u64,
}