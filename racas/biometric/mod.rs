use alloc::vec::Vec;

#[derive(Debug, Clone)]
pub struct BiometricProof {
    pub method: BiometricMethod,
    pub feature_hash: [u8; 32],
    pub sensor_signature: Vec<u8>,
    pub device_attestation: Vec<u8>,
    pub captured_at: u64,
    pub confidence: f32,
}

#[derive(Debug, Clone, Copy)]
pub enum BiometricMethod {
    Fingerprint,
    FaceID,
    IrisScan,
    VoicePrint,
    BCI,
    MultiFactor,
}