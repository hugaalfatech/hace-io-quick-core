use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use hace_fem_fah::FahValidatorCore;
use hacetime::capsule::{CapsuleId, CapsuleVersion, WasmCapsule};
use hacetime::context::{HacetoContext, PermitToken};
use hacetime::engine::{HacetimeEngine, HacetimeExecutor};
use hacetime::fuel::{FuelEvent, FuelReporter};
use hacetime::metering::{EnergyBudget, Metering};
use hacetime::pre_execution::{ModuleHash, PreExecutionValidator, SealSignature};
use hacetime::seal::{MetaVersion, SealSig, SealVerifier};
use hacetime::step::{StepFault, StepResult};
use rr_cesi_core::authority::apa::ApaEvidence;
use rr_cesi_core::authority::asc::AscWeights;
use rr_cesi_core::core::error::CesiError;
use rr_cesi_core::core::types::{CesiInput, CesiOutput, ToleranceSnapshot};
use rr_cesi_core::metric::astc::AstcMeta;
use rr_cesi_core::socket::abi::Slice;
use rr_fem_zes::{LiteExecutionInput, ZELiteEngine, ZESlot};
use rr_wasm_runtime::{RuntimeError, WasmRuntime};

use crate::bridge::{ExecutionBridge, HandoffReceipt};
use crate::error::{HyloaderError, Result};
use crate::types::{ExecutionCapsule, RuntimeClass};

#[derive(Debug, Clone)]
pub struct FullStackBridgeConfig {
    pub default_fuel_limit: u64,
    pub ze_slot: ZESlot,
}

impl Default for FullStackBridgeConfig {
    fn default() -> Self {
        Self {
            default_fuel_limit: 200_000,
            ze_slot: ZESlot::AIAdvisor,
        }
    }
}

pub struct FullStackBridge {
    runtime: Arc<WasmRuntime>,
    hacetime: Mutex<DefaultHacetimeEngine>,
    ze_engine: Mutex<ZELiteEngine>,
    fah_validator: FahValidatorCore,
    config: FullStackBridgeConfig,
}

type DefaultHacetimeEngine =
    HacetimeEngine<HashBoundPreValidator, PermissiveSealVerifier, BudgetMeter, NullFuelReporter>;

impl FullStackBridge {
    pub fn new(runtime: Arc<WasmRuntime>, config: FullStackBridgeConfig) -> Self {
        Self {
            runtime,
            hacetime: Mutex::new(HacetimeEngine::new(
                HashBoundPreValidator,
                PermissiveSealVerifier,
                BudgetMeter,
                NullFuelReporter,
            )),
            ze_engine: Mutex::new(ZELiteEngine::default()),
            fah_validator: FahValidatorCore::default(),
            config,
        }
    }
}

impl ExecutionBridge for FullStackBridge {
    fn handoff(&self, capsule: ExecutionCapsule) -> Result<HandoffReceipt> {
        let mut last_output = Vec::new();
        let mut processed = 0usize;

        for artifact_id in &capsule.linked.order {
            let loaded = capsule
                .loaded
                .get(artifact_id)
                .ok_or_else(|| HyloaderError::ArtifactMissing(artifact_id.clone()))?;
            let resolved = capsule
                .resolved
                .get(artifact_id)
                .ok_or_else(|| HyloaderError::ArtifactMissing(artifact_id.clone()))?;

            let source_hint = format!(
                "path={}::uri={}::bytes={}",
                loaded.artifact.path,
                resolved.fetch_uri,
                resolved.bytes.as_ref().map(|it| it.len()).unwrap_or(0)
            );

            self.fah_validator
                .validate_synthetic(
                    loaded.artifact.kind.as_str(),
                    &loaded.artifact.id,
                    runtime_class_str(loaded.artifact.runtime),
                    &source_hint,
                    loaded.artifact.expected_fah.as_deref(),
                )
                .map_err(|err| HyloaderError::Validation(err.to_string()))?;

            if loaded.artifact.runtime != RuntimeClass::Wasm {
                processed += 1;
                continue;
            }

            let wasm = resolved.bytes.as_deref().ok_or_else(|| {
                HyloaderError::Runtime(format!(
                    "artifact '{}' has no wasm bytes",
                    loaded.artifact.id
                ))
            })?;

            let module_hash = self
                .runtime
                .prepare(wasm)
                .map_err(|err| HyloaderError::Runtime(err.to_string()))?;

            let mut ctx =
                HacetoContext::new(PermitToken(0), EnergyBudget(self.config.default_fuel_limit));

            let runtime_capsule = WasmCapsule {
                id: CapsuleId(make_capsule_id(&loaded.artifact.id)),
                version: CapsuleVersion(1),
                module: ModuleHash(module_hash),
                bytes: wasm,
                seal: None,
            };

            let step = self
                .hacetime
                .lock()
                .map_err(|_| HyloaderError::LockPoisoned("full_stack.hacetime"))?
                .execute(runtime_capsule, &mut ctx);

            match step {
                StepResult::Ready => {}
                StepResult::Pending => {
                    return Err(HyloaderError::Bridge(
                        "hacetime returned pending in synchronous path".to_owned(),
                    ))
                }
                StepResult::Failed(fault) => {
                    return Err(HyloaderError::Bridge(format!(
                        "hacetime pre-exec failed: {}",
                        step_fault_name(fault)
                    )))
                }
            }

            let cesi_input = make_cesi_input(last_output.as_slice());
            let cesi_output = cesi_runtime_execute(&cesi_input, self.runtime.as_ref(), wasm)
                .map_err(|err| HyloaderError::Bridge(err.to_string()))?;

            last_output = cesi_output.output;
            processed += 1;
        }

        let mut ze_input = LiteExecutionInput::new(
            self.config.ze_slot,
            make_event_id(&capsule.graph.root),
            last_output.clone(),
            now_ms(),
        );
        ze_input.anchor = true;

        let ze_evidence = self
            .ze_engine
            .lock()
            .map_err(|_| HyloaderError::LockPoisoned("full_stack.ze_engine"))?
            .execute(ze_input)
            .map_err(|err| HyloaderError::Bridge(err.to_string()))?;

        Ok(HandoffReceipt {
            root_artifact: capsule.graph.root.clone(),
            handed_off_at: std::time::Instant::now(),
            target: "hyloader::full_stack_bridge".to_owned(),
            processed_artifacts: processed,
            output_hash: Some(hash_output(&last_output)),
            ze_event_hash: Some(ze_evidence.event_hash),
        })
    }
}

struct HashBoundPreValidator;

impl PreExecutionValidator for HashBoundPreValidator {
    fn verify_module(&self, module: ModuleHash) -> bool {
        module.0 != [0; 32]
    }

    fn verify_signature(&self, _sig: SealSignature) -> bool {
        true
    }
}

struct PermissiveSealVerifier;

impl SealVerifier for PermissiveSealVerifier {
    fn verify(&self, _sig: SealSig, _version: MetaVersion) -> bool {
        true
    }
}

struct BudgetMeter;

impl Metering for BudgetMeter {
    fn charge(&mut self, budget: EnergyBudget, amount: EnergyBudget) -> EnergyBudget {
        EnergyBudget(budget.0.saturating_sub(amount.0))
    }
}

struct NullFuelReporter;

impl FuelReporter for NullFuelReporter {
    fn emit_fuel(&mut self, _event: FuelEvent) {}
}

#[rr_cesi_macro::cesi]
fn cesi_runtime_execute(
    input: &CesiInput,
    runtime: &WasmRuntime,
    wasm: &[u8],
) -> core::result::Result<CesiOutput, CesiError> {
    let output = runtime
        .execute(wasm, &input.payload)
        .map_err(map_runtime_error_to_cesi)?;

    Ok(CesiOutput::accepted(
        output.output,
        ToleranceSnapshot::default(),
    ))
}

fn map_runtime_error_to_cesi(err: RuntimeError) -> CesiError {
    match err {
        RuntimeError::EmptyModule => CesiError::AbiMismatch,
        RuntimeError::MissingEntrypoint(_) => CesiError::InvalidOutput,
        RuntimeError::Compile(_) => CesiError::AbiMismatch,
        RuntimeError::Instantiate(_) => CesiError::InvalidOutput,
        RuntimeError::Execute(_) => CesiError::InvalidOutput,
        RuntimeError::Cache(_) => CesiError::DeterminismViolation,
        RuntimeError::Io(_) => CesiError::InvalidOutput,
        RuntimeError::Unsupported(_) => CesiError::InvalidOutput,
    }
}

fn make_cesi_input(payload: &[u8]) -> CesiInput {
    let payload_vec = payload.to_vec();
    let len = i32::try_from(payload_vec.len()).unwrap_or(i32::MAX);

    CesiInput {
        payload: payload_vec,
        input_slice: Slice::new(0, len),
        astc: Some(AstcMeta {
            temporal_slot: 1,
            context_hash: [1; 32],
            authority_weight_bp: 8_500,
        }),
        apa: ApaEvidence {
            signer: [7; 32],
            signature_valid: true,
        },
        asc: AscWeights {
            hi: 3_000,
            sw: 2_500,
            hw: 2_000,
            os: 1_500,
            threshold: 8_000,
        },
    }
}

fn runtime_class_str(class: RuntimeClass) -> &'static str {
    match class {
        RuntimeClass::Wasm => "wasm",
        RuntimeClass::So => "so",
        RuntimeClass::Dll => "dll",
        RuntimeClass::Native => "native",
    }
}

fn step_fault_name(fault: StepFault) -> &'static str {
    match fault {
        StepFault::InvalidModule => "invalid_module",
        StepFault::Unauthorized => "unauthorized",
        StepFault::OutOfFuel => "out_of_fuel",
        StepFault::DeterminismViolation => "determinism_violation",
        StepFault::Trap => "trap",
    }
}

fn make_capsule_id(seed: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, b) in seed.as_bytes().iter().enumerate() {
        let lane = i & 31;
        out[lane] = out[lane]
            .wrapping_add(*b)
            .rotate_left(((i as u32) & 0x07) + 1);
    }
    out
}

fn make_event_id(seed: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, b) in seed.as_bytes().iter().enumerate() {
        let lane = i & 15;
        out[lane] ^= b.wrapping_add(i as u8);
    }
    out
}

fn now_ms() -> u64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
        Err(_) => 0,
    }
}

fn hash_output(output: &[u8]) -> [u8; 32] {
    let mut hash = [0u8; 32];
    for (idx, byte) in output.iter().enumerate() {
        let lane = idx & 31;
        hash[lane] = hash[lane]
            .wrapping_add(*byte)
            .rotate_left(((idx as u32) & 0x07) + 1);
        hash[(lane + 13) & 31] ^= byte.wrapping_add(idx as u8);
    }
    hash
}
