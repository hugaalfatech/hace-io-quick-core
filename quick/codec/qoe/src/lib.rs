/// Quick On-the-Wire Encoding (QOE) v1
///
/// Bit-packed CVID bundle for QUIC transport parameters.

pub const QOE_MAGIC: u8 = 0x51;

#[derive(Clone, Debug)]
pub struct CvidWireInput {
    pub atp: f32,
    pub gov: f32,
    pub ry: u8,
    pub rl: u8,
    pub confidential_commitment: [u8; 32],
}

#[repr(C, packed)]
#[derive(Clone, Debug)]
pub struct QuickCvidWire {
    pub header: u8,
    pub trust_scores: u16,
    pub node_info: u16,
    pub confidential_hash: [u8; 32],
}

impl QuickCvidWire {
    pub fn pack(cvid: &CvidWireInput) -> Vec<u8> {
        let atp = scale_f32_to_u8(cvid.atp);
        let gov = scale_f32_to_u8(cvid.gov);
        let trust_scores = ((atp as u16) << 8) | gov as u16;

        let ry = cvid.ry & 0x0f;
        let rl = cvid.rl & 0x0f;
        let node_info = ((ry as u16) << 4) | rl as u16;

        let mut buffer = Vec::with_capacity(1 + 2 + 2 + 32);
        buffer.push(QOE_MAGIC);
        buffer.extend_from_slice(&trust_scores.to_le_bytes());
        buffer.extend_from_slice(&node_info.to_le_bytes());
        buffer.extend_from_slice(&cvid.confidential_commitment);
        buffer
    }

    pub fn unpack(data: &[u8]) -> Option<Self> {
        if data.len() < 1 + 2 + 2 + 32 {
            return None;
        }

        let header = data[0];
        let trust_scores = u16::from_le_bytes([data[1], data[2]]);
        let node_info = u16::from_le_bytes([data[3], data[4]]);
        let mut confidential_hash = [0u8; 32];
        confidential_hash.copy_from_slice(&data[5..37]);

        Some(Self {
            header,
            trust_scores,
            node_info,
            confidential_hash,
        })
    }
}

fn scale_f32_to_u8(value: f32) -> u8 {
    let clamped = value.clamp(0.0, 1.0);
    (clamped * 255.0).round() as u8
}
