/// Quick Identity Bridge (QIB) — bind CVID ticket to transport without semantic leak.

use crate::codec::qoe::{CvidWireInput, QuickCvidWire};

pub const CVID_TICKET_PARAM_ID: u16 = 0x4141;

#[derive(Clone, Debug)]
pub struct QuickIdentityHeader {
    pub aid_hash: [u8; 32],
    pub cvid_ticket: Vec<u8>,
    pub rc_hash: [u8; 32],
}

pub struct TransportParam {
    pub id: u16,
    pub value: Vec<u8>,
}

pub trait TicketVerifier: Send + Sync {
    fn verify_ticket_integrity(&self, ticket: &[u8]) -> bool;
}

pub struct QuickIdentityBridge<V: TicketVerifier> {
    verifier: V,
}

impl<V: TicketVerifier> QuickIdentityBridge<V> {
    pub fn new(verifier: V) -> Self {
        Self { verifier }
    }

    /// QIDE prepares the identity header for QUICK.
    pub fn wrap_execution_context(
        &self,
        aid_hash: [u8; 32],
        context_ticket: Vec<u8>,
        rc_hash: [u8; 32],
    ) -> QuickIdentityHeader {
        QuickIdentityHeader {
            aid_hash,
            cvid_ticket: context_ticket,
            rc_hash,
        }
    }

    pub fn wrap_execution_context_wire(
        &self,
        aid_hash: [u8; 32],
        cvid: &CvidWireInput,
        rc_hash: [u8; 32],
    ) -> QuickIdentityHeader {
        let ticket = QuickCvidWire::pack(cvid);
        self.wrap_execution_context(aid_hash, ticket, rc_hash)
    }

    /// QUICK validates ticket integrity via AIDE (no parsing in QUICK).
    pub fn validate_on_wire(&self, header: &QuickIdentityHeader) -> bool {
        self.verifier.verify_ticket_integrity(&header.cvid_ticket)
    }

    /// Encode identity header into a transport parameter payload.
    pub fn encode_transport_param(&self, header: &QuickIdentityHeader) -> TransportParam {
        let mut buf = Vec::with_capacity(32 + 2 + header.cvid_ticket.len() + 32);
        buf.extend_from_slice(&header.aid_hash);
        let ticket_len = header.cvid_ticket.len() as u16;
        buf.extend_from_slice(&ticket_len.to_le_bytes());
        buf.extend_from_slice(&header.cvid_ticket);
        buf.extend_from_slice(&header.rc_hash);

        TransportParam {
            id: CVID_TICKET_PARAM_ID,
            value: buf,
        }
    }
}
