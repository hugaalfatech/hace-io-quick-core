#![allow(dead_code)]

use alloc::string::String;
use alloc::vec::Vec;

use hace_fem_raci_envelope::{RacEnvelope, RacLevel};
use hace_fem_raci_jid_linker::{fid_from_envelope, jump_execute, Fid};
use hace_fem_racin_shared_memory::{Region, SharedMemory};
use rr_cesi_core::authority::apa::ApaEvidence;
use rr_cesi_core::authority::asc::AscWeights;
use rr_cesi_core::core::error::CesiError;
use rr_cesi_core::core::orchestrator::CesiOrchestrator;
use rr_cesi_core::core::types::{CesiInput, CesiOutput, ToleranceSnapshot};
use rr_cesi_core::metric::astc::AstcMeta;
use rr_cesi_core::socket::abi::Slice;
use rr_fem_zes::standard::{
    DeterministicCircuitEngine, InMemoryAlrLedger, InMemoryPolyLedgerAnchor, ZEStandardEngine,
};
use rr_fem_zes::types::{ExecutionContext, StandardExecutionInput, ZESlot};
use rr_infra_alr_core::commit::{
    AlrRecord, DeterministicAlrRecordBuilder, DeterministicAreVerifier, NoopStateApplier,
};
use rr_ze_lite::LenientSignatureEngine;
use spin::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RacError {
    Unauthorized,
    InvalidLevel,
    InvalidJid,
    ExecutionFailed,
    InvalidSharedMemory,
    CesiFailure,
    LegalizationFailed,
}

pub fn execute_envelope(env: &RacEnvelope) -> Result<i32, RacError> {
    execute_envelope_with_shared(env, None)
}

pub fn drain_alr_log() -> Vec<AlrRecord> {
    let mut guard = ALR_LOG.lock();
    core::mem::take(&mut *guard)
}

pub fn execute_envelope_with_shared(
    env: &RacEnvelope,
    shared: Option<&mut SharedMemory<'_>>,
) -> Result<i32, RacError> {
    enforce_ara(env)?;
    match env.rac_level {
        x if x == RacLevel::Raci as u32 => exec_raci(env),
        x if x == RacLevel::Racin as u32 => exec_racin(env, shared),
        x if x == RacLevel::Racex as u32 => Err(RacError::InvalidLevel),
        _ => Err(RacError::InvalidLevel),
    }
}

fn exec_raci(env: &RacEnvelope) -> Result<i32, RacError> {
    let payload_ptr = env.payload_ptr();
    let fid = fid_from_envelope(env);
    let payload_slice =
        unsafe { core::slice::from_raw_parts(payload_ptr, env.payload_len as usize) };
    exec_with_cesi_and_ze(env, fid, payload_ptr, env.payload_len, payload_slice)
}

fn exec_racin(
    env: &RacEnvelope,
    shared: Option<&mut SharedMemory<'_>>,
) -> Result<i32, RacError> {
    let shared = shared.ok_or(RacError::InvalidSharedMemory)?;
    let region = Region {
        id: 0,
        offset: env.payload_offset,
        len: env.payload_len,
    };
    let slice = shared
        .slice(region)
        .map_err(|_| RacError::InvalidSharedMemory)?;
    let fid = fid_from_envelope(env);
    exec_with_cesi_and_ze(env, fid, slice.as_ptr(), slice.len() as u32, slice)
}

fn enforce_ara(env: &RacEnvelope) -> Result<(), RacError> {
    let required = match env.rac_level {
        x if x == RacLevel::Raci as u32 => 0b11,
        x if x == RacLevel::Racin as u32 => 0b111,
        x if x == RacLevel::Racex as u32 => 0b1111,
        _ => return Err(RacError::InvalidLevel),
    };

    if env.ara_mask & required != required {
        return Err(RacError::Unauthorized);
    }
    Ok(())
}

struct AlignedPayload {
    buf: Vec<u8>,
    len: usize,
}

impl AlignedPayload {
    fn new(input: &[u8]) -> Self {
        let words_len = (input.len() + 7) / 8;
        let mut words = core::mem::ManuallyDrop::new(vec![0u64; words_len]);
        let ptr = words.as_mut_ptr() as *mut u8;
        let total = words_len * 8;
        let mut buf = unsafe { Vec::from_raw_parts(ptr, total, total) };
        if !input.is_empty() {
            buf[..input.len()].copy_from_slice(input);
        }
        Self {
            buf,
            len: input.len(),
        }
    }
}

static ALR_LOG: Mutex<Vec<AlrRecord>> = Mutex::new(Vec::new());
static ZE_ENGINE: Mutex<Option<ZEStandardEngine<
    LenientSignatureEngine,
    InMemoryAlrLedger,
    InMemoryPolyLedgerAnchor,
    DeterministicCircuitEngine,
    NoopStateApplier,
    DeterministicAreVerifier,
    DeterministicAlrRecordBuilder,
>>> = Mutex::new(None);

fn exec_with_cesi_and_ze(
    env: &RacEnvelope,
    fid: Fid,
    payload_ptr: *const u8,
    payload_len: u32,
    payload: &[u8],
) -> Result<i32, RacError> {
    let aligned = AlignedPayload::new(payload);
    let cesi_input = build_cesi_input(aligned);
    let orchestrator = CesiOrchestrator::default();

    let mut result_code: i32 = 0;
    let cesi_output = orchestrator
        .execute_with(&cesi_input, || {
            result_code = unsafe { jump_execute(env.fan, fid, payload_ptr, payload_len) }
                .map_err(|_| CesiError::InvalidOutput)?;
            let output = result_code.to_le_bytes().to_vec();
            Ok(CesiOutput::accepted(
                output,
                ToleranceSnapshot::default(),
            ))
        })
        .map_err(|_| RacError::CesiFailure)?;

    if cesi_output.output.is_empty() {
        return Err(RacError::CesiFailure);
    }

    emit_ze_alr(env, payload, result_code)?;

    Ok(result_code)
}

fn build_cesi_input(aligned: AlignedPayload) -> CesiInput {
    let slice = Slice::new(0, aligned.len as i32);
    CesiInput {
        payload: aligned.buf,
        input_slice: slice,
        astc: Some(AstcMeta {
            temporal_slot: 1,
            context_hash: [1; 32],
            authority_weight_bp: 8_000,
        }),
        apa: ApaEvidence {
            signer: [2; 32],
            signature_valid: true,
        },
        asc: AscWeights {
            hi: 4_000,
            sw: 2_500,
            hw: 2_500,
            os: 1_000,
            threshold: 8_000,
        },
    }
}

fn emit_ze_alr(env: &RacEnvelope, payload: &[u8], result_code: i32) -> Result<(), RacError> {
    let mut combined = Vec::with_capacity(payload.len() + 4);
    combined.extend_from_slice(payload);
    combined.extend_from_slice(&result_code.to_le_bytes());

    let mut event_id = [0u8; 16];
    event_id[..8].copy_from_slice(&env.execution_id.to_le_bytes());
    event_id[8..].copy_from_slice(&env.hlc.to_le_bytes());

    let mut input =
        StandardExecutionInput::new(make_alr_id(env), ZESlot::CompositeTransaction, combined, ts(env));
    input.event_id = event_id;

    let mut exec = ExecutionContext::empty();
    exec.rc_hash = ((env.meid as u128) << 16) | (env.fan as u128);
    exec.causality_seq = env.execution_id;
    exec.causality_hash = env.hlc as u128;
    input.execution = exec;

    let mut engine_guard = ZE_ENGINE.lock();
    if engine_guard.is_none() {
        *engine_guard = Some(ZEStandardEngine::new(
            LenientSignatureEngine::default(),
            InMemoryAlrLedger::default(),
            InMemoryPolyLedgerAnchor::default(),
            DeterministicCircuitEngine::default(),
            NoopStateApplier::default(),
            DeterministicAreVerifier::default(),
            DeterministicAlrRecordBuilder::default(),
        ));
    }

    let engine = engine_guard.as_mut().ok_or(RacError::LegalizationFailed)?;
    let evidence = engine.execute(input).map_err(|_| RacError::LegalizationFailed)?;

    ALR_LOG.lock().push(evidence.alr);
    Ok(())
}

fn make_alr_id(env: &RacEnvelope) -> String {
    let mut out = String::from("alr:rac:");
    out.push_str(&hex_u64(env.meid));
    out.push(':');
    out.push_str(&hex_u16(env.fan));
    out.push(':');
    out.push_str(&hex_u64(env.execution_id));
    out
}

fn ts(env: &RacEnvelope) -> u64 {
    if env.hlc == 0 { 1 } else { env.hlc }
}

fn hex_u16(value: u16) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = [b'0'; 4];
    out[0] = HEX[((value >> 12) & 0xF) as usize];
    out[1] = HEX[((value >> 8) & 0xF) as usize];
    out[2] = HEX[((value >> 4) & 0xF) as usize];
    out[3] = HEX[(value & 0xF) as usize];
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_u64(value: u64) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = [b'0'; 16];
    let mut shift = 60;
    let mut i = 0;
    while i < 16 {
        out[i] = HEX[((value >> shift) & 0xF) as usize];
        shift -= 4;
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
