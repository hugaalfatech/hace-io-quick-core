#![allow(dead_code)]

use rr_ze_lite::DeterministicHashEngine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fbi128 {
    pub bytes: [u8; 16],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RacUriParts {
    pub ns_id: u16,
    pub ty: u8,
    pub version: u8,
    pub gate: u8,
    pub rna_hash48: u64,
    pub port: u16,
    pub allia_id: u16,
    pub feature_id: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RacUriScheme {
    Rac,
    RacStream,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RacProtocolGroup {
    Racex,
    Racin,
    Raci,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UriError {
    InvalidPrefix,
    InvalidFormat,
    InvalidHex,
    InvalidNumber,
    NoRoute,
}

pub fn parse_rac_uri(input: &str) -> Result<RacUriParts, UriError> {
    let (_scheme, parts) = parse_rac_uri_with_scheme(input)?;
    Ok(parts)
}

pub fn parse_rac_uri_with_scheme(input: &str) -> Result<(RacUriScheme, RacUriParts), UriError> {
    let mut s = input;
    let scheme = if let Some(rest) = s.strip_prefix("rac+stream:/") {
        s = rest;
        RacUriScheme::RacStream
    } else if let Some(rest) = s.strip_prefix("rac:/") {
        s = rest;
        RacUriScheme::Rac
    } else {
        return Err(UriError::InvalidPrefix);
    };

    let (ns_type, rest) = split_once(s, '/')?;
    let (ns, ty, ver) = parse_ns_type(ns_type)?;

    // rest: gate:rna:port/allia/feature/*
    let (gate_part, rest) = split_once(rest, '/')?;
    let (gate, rna_hash, port) = parse_gate_rna_port(gate_part)?;

    let (allia, rest) = split_once(rest, '/')?;
    let (feature, _tail) = split_feature(rest)?;

    Ok((scheme, RacUriParts {
        ns_id: fnv1a16(ns.as_bytes()),
        ty,
        version: ver,
        gate,
        rna_hash48: rna_hash,
        port,
        allia_id: fnv1a16(allia.as_bytes()),
        feature_id: fnv1a16(feature.as_bytes()),
    }))
}

pub fn classify_rac_group(parts: &RacUriParts, scheme: RacUriScheme) -> RacProtocolGroup {
    if matches!(scheme, RacUriScheme::RacStream) {
        return RacProtocolGroup::Racex;
    }
    match parts.ty {
        // ABI + Hostcall + E2E + A2A
        0x1 | 0x5 | 0x6 | 0x9 => RacProtocolGroup::Raci,
        // FFI + IPC + Wasm host-call
        0x2 | 0x7 | 0x8 => RacProtocolGroup::Racin,
        _ => RacProtocolGroup::Racex,
    }
}

pub fn encode_fbi128(parts: RacUriParts) -> Fbi128 {
    let mut val: u128 = 0;
    val |= (parts.ns_id as u128) << 112;
    val |= (parts.ty as u128) << 108;
    val |= (parts.version as u128) << 104;
    val |= (parts.gate as u128) << 100;
    val |= ((parts.rna_hash48 as u128) & 0xFFFF_FFFF_FFFF) << 52;
    val |= (parts.port as u128) << 36;
    val |= (parts.allia_id as u128) << 20;
    val |= (parts.feature_id as u128) << 4;
    Fbi128 {
        bytes: val.to_be_bytes(),
    }
}

pub fn resolve_uri_to_jid(input: &str) -> Result<u16, UriError> {
    let parts = parse_rac_uri(input)?;
    let fbi = encode_fbi128(parts);
    if let Some(jid) = crate::route::lookup_jid(&fbi) {
        return Ok(jid);
    }
    Err(UriError::NoRoute)
}

fn split_once<'a>(input: &'a str, delim: char) -> Result<(&'a str, &'a str), UriError> {
    let mut iter = input.splitn(2, delim);
    let a = iter.next().ok_or(UriError::InvalidFormat)?;
    let b = iter.next().ok_or(UriError::InvalidFormat)?;
    Ok((a, b))
}

fn parse_ns_type(input: &str) -> Result<(&str, u8, u8), UriError> {
    // <ns>.<type>.v<ver>
    let (ns, rest) = split_once(input, '.')?;
    let (ty_str, ver_str) = split_once(rest, '.')?;
    let ver = ver_str.strip_prefix('v').ok_or(UriError::InvalidFormat)?;
    let ty = match ty_str {
        "abi" => 0x1,
        "ffi" => 0x2,
        "rpc" => 0x3,
        "ws" => 0x4,
        "a2a" => 0x5,
        "e2e" => 0x6,
        "ipc" => 0x7,
        "hc" | "hostcall" => 0x8,
        "mcp" => 0xA,
        "grpc" => 0xB,
        "api" | "http3" => 0xC,
        "p2p" => 0xD,
        "quic" => 0xE,
        _ => return Err(UriError::InvalidFormat),
    };
    let ver_num = parse_u8(ver)?;
    Ok((ns, ty, ver_num))
}

fn parse_gate_rna_port(input: &str) -> Result<(u8, u64, u16), UriError> {
    // <gate>:<rna>:<port>
    let (gate_str, rest) = split_once(input, ':')?;
    let (rna_str, port_str) = split_once(rest, ':')?;
    let gate = match gate_str {
        "loc" => 0x1,
        "ant" => 0x2,
        "nitro" => 0x3,
        "mesh" => 0x4,
        _ => return Err(UriError::InvalidFormat),
    };

    let rna_hex = rna_str.strip_prefix("rna:").unwrap_or(rna_str);
    let rna_bytes = decode_hex32(rna_hex)?;
    let rna_hash = DeterministicHashEngine::hash_bytes(&rna_bytes);
    let rna_hash48 = truncate48(rna_hash);

    let port = parse_u16(port_str)?;
    Ok((gate, rna_hash48, port))
}

fn split_feature<'a>(input: &'a str) -> Result<(&'a str, &'a str), UriError> {
    if let Some((feature, tail)) = input.split_once('/') {
        Ok((feature, tail))
    } else {
        Ok((input, ""))
    }
}

fn parse_u8(input: &str) -> Result<u8, UriError> {
    input.parse::<u8>().map_err(|_| UriError::InvalidNumber)
}

fn parse_u16(input: &str) -> Result<u16, UriError> {
    input.parse::<u16>().map_err(|_| UriError::InvalidNumber)
}

fn decode_hex32(input: &str) -> Result<[u8; 32], UriError> {
    let bytes = input.as_bytes();
    if bytes.len() != 64 {
        return Err(UriError::InvalidHex);
    }
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        let hi = hex_val(bytes[i * 2])?;
        let lo = hex_val(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
        i += 1;
    }
    Ok(out)
}

fn hex_val(b: u8) -> Result<u8, UriError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(10 + (b - b'a')),
        b'A'..=b'F' => Ok(10 + (b - b'A')),
        _ => Err(UriError::InvalidHex),
    }
}

fn truncate48(hash: [u8; 32]) -> u64 {
    let mut buf = [0u8; 8];
    buf[..6].copy_from_slice(&hash[0..6]);
    u64::from_be_bytes(buf) & 0xFFFF_FFFF_FFFF
}

fn fnv1a16(bytes: &[u8]) -> u16 {
    let mut hash: u32 = 0x811C9DC5;
    for &b in bytes {
        hash ^= b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    (hash as u16).wrapping_add(1)
}

#[cfg(test)]
mod tests {
    use super::{classify_rac_group, parse_rac_uri, parse_rac_uri_with_scheme, RacProtocolGroup, RacUriScheme};

    #[test]
    fn parses_rac_stream_scheme() {
        let (scheme, parts) = parse_rac_uri_with_scheme(
            "rac+stream:/demo.quic.v1/loc:rna:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff:3618/allia/feature/*",
        )
        .expect("parse");
        assert_eq!(scheme, RacUriScheme::RacStream);
        assert_eq!(parts.port, 3618);
        assert_eq!(classify_rac_group(&parts, scheme), RacProtocolGroup::Racex);
    }

    #[test]
    fn parses_legacy_rac_uri() {
        let parts = parse_rac_uri(
            "rac:/demo.abi.v1/loc:rna:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff:3618/allia/feature/*",
        )
        .expect("parse");
        assert_eq!(parts.version, 1);
    }
}
