use serde::{de::DeserializeOwned, Serialize};

use crate::error::Result;

pub mod qoe;

pub fn encode_atrino<T: Serialize>(payload: &T) -> Result<Vec<u8>> {
    Ok(bincode::serialize(payload)?)
}

pub fn decode_aton<T: DeserializeOwned>(data: &[u8]) -> Result<T> {
    Ok(bincode::deserialize(data)?)
}

pub use qoe::{CvidWireInput, QuickCvidWire, QOE_MAGIC};
