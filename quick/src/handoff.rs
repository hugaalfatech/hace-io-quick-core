use crate::error::Result;

#[derive(Clone, Debug)]
pub struct CvidFragment {
    pub atp: f32,
    pub expiry: u64,
    pub signature: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct QuickHandoff {
    pub rna_id: [u8; 32],
    pub aid_hash: [u8; 32],
    pub cvid_fragment: CvidFragment,
    pub intent_id: [u8; 16],
    pub rrp_pointer: Vec<u8>,
    pub rc_hash: [u8; 32],
    pub priority: u8,
    pub ttl: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct WireHeader {
    pub version: u8,
    pub aid_hash: [u8; 32],
    pub rna_id: [u8; 32],
    pub intent_id: [u8; 16],
    pub cvid_atp: f32,
    pub ttl: u32,
    pub flags: u8,
}

impl WireHeader {
    pub fn from_handoff(handoff: &QuickHandoff, flags: u8) -> Self {
        Self {
            version: 1,
            aid_hash: handoff.aid_hash,
            rna_id: handoff.rna_id,
            intent_id: handoff.intent_id,
            cvid_atp: handoff.cvid_fragment.atp,
            ttl: handoff.ttl,
            flags,
        }
    }
}

pub fn encode_wire_header(header: &WireHeader) -> Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(1 + 32 + 32 + 16 + 4 + 4 + 1);
    buf.push(header.version);
    buf.extend_from_slice(&header.aid_hash);
    buf.extend_from_slice(&header.rna_id);
    buf.extend_from_slice(&header.intent_id);
    buf.extend_from_slice(&header.cvid_atp.to_le_bytes());
    buf.extend_from_slice(&header.ttl.to_le_bytes());
    buf.push(header.flags);
    Ok(buf)
}

pub fn encode_handoff_header(handoff: &QuickHandoff) -> Result<Vec<u8>> {
    let header = WireHeader::from_handoff(handoff, handoff.priority);
    encode_wire_header(&header)
}
