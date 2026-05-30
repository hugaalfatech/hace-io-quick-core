//! hace-io-xloader â€” Static runtime capability selector (Devnet)
//! path: t:/hace/engine/hace/io/xloader/src/lib.rs
//!
//! XLoader selects which modules are active at startup based on a profile.
//! All dispatch goes through the typed XLoader::dispatch() wrapper.
//!
//! CRD audit fixes applied (3/3):
//!   1. Duplicate capability guard (panic on conflict)
//!   2. Dispatch wrapper (XRequest typed routing â€” no direct module calls)
//!   3. Removed sync_all() â€” Devnet speed first, durability later
//!
//! Future: replace match-based new() with Dyloader (WASM dynamic dispatch)
//! without changing callers.

use std::collections::HashMap;
use serde::{Deserialize, Serialize};

// ============================================================
// CAPABILITY â€” what a module can do
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Capability {
    // Core (always available in minimal profile)
    AepeBasic,   // count WIC/TIC, return total_e
    PlmeFile,    // append-only file log (devnet PLME)
    // Governance (requires "governance" profile or feature)
    GovaMock,    // always-approve GOVA stub
    // Future placeholders (not active in v0.1)
    // AepeFull,
    // PlmeSqlite,
    // EnergaRouter,
}

impl std::fmt::Display for Capability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AepeBasic  => write!(f, "AepeBasic"),
            Self::PlmeFile   => write!(f, "PlmeFile"),
            Self::GovaMock   => write!(f, "GovaMock"),
        }
    }
}

// ============================================================
// RUNTIME CONTEXT â€” passed to on_load
// ============================================================

#[derive(Debug, Default)]
pub struct RuntimeCtx {
    pub node_id: String,
    pub profile:  String,
}

// ============================================================
// XMODULE TRAIT
// ============================================================

pub trait XModule: Send + Sync {
    fn name(&self) -> &'static str;
    fn capability(&self) -> Capability;
    // FIX CRD: immutable ctx (was &mut RuntimeCtx â€” unnecessary)
    fn on_load(&self, _ctx: &RuntimeCtx) -> Result<(), String> { Ok(()) }
    fn handle(&self, input: &[u8]) -> Result<Vec<u8>, String>;
}

// ============================================================
// XREQUEST â€” typed dispatch wrapper (CRD fix #2)
// ============================================================

#[derive(Debug)]
pub struct XRequest {
    pub capability: Capability,
    pub payload:    Vec<u8>,
}

impl XRequest {
    pub fn new(cap: Capability, payload: Vec<u8>) -> Self {
        Self { capability: cap, payload }
    }
    pub fn json(cap: Capability, value: &serde_json::Value) -> Result<Self, String> {
        let payload = serde_json::to_vec(value)
            .map_err(|e| format!("XRequest::json serialize: {e}"))?;
        Ok(Self::new(cap, payload))
    }
}

// ============================================================
// MODULES
// ============================================================

// -- AEPE Basic ---

struct AepeBasic;

#[derive(Deserialize)]
struct AepeInput { wic: u64, tic: u64 }

#[derive(Serialize)]
struct AepeOutput { total_e: u64 }

impl XModule for AepeBasic {
    fn name(&self) -> &'static str { "aepe_basic" }
    fn capability(&self) -> Capability { Capability::AepeBasic }
    fn handle(&self, input: &[u8]) -> Result<Vec<u8>, String> {
        let inp: AepeInput = serde_json::from_slice(input)
            .map_err(|e| format!("AepeBasic parse: {e}"))?;
        let total_e = inp.wic * 10_000 + inp.tic * 5_000_000;
        serde_json::to_vec(&AepeOutput { total_e })
            .map_err(|e| format!("AepeBasic serialize: {e}"))
    }
}

// -- PLME File ---

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Mutex;

struct PlmeFile { file: Mutex<std::fs::File> }

impl PlmeFile {
    fn open(path: &str) -> Self {
        let file = OpenOptions::new().create(true).append(true).open(path)
            .expect("PlmeFile: cannot open log");
        Self { file: Mutex::new(file) }
    }
}

impl XModule for PlmeFile {
    fn name(&self) -> &'static str { "plme_file" }
    fn capability(&self) -> Capability { Capability::PlmeFile }
    fn handle(&self, input: &[u8]) -> Result<Vec<u8>, String> {
        let entry = String::from_utf8_lossy(input);
        let mut f = self.file.lock().map_err(|e| format!("PlmeFile lock: {e}"))?;
        writeln!(f, "{entry}").map_err(|e| format!("PlmeFile write: {e}"))?;
        // CRD fix #3: NO sync_all() â€” Devnet speed > durability
        Ok(b"{\"status\":\"logged\"}".to_vec())
    }
}

// -- GOVA Mock ---

struct GovaMock;

impl XModule for GovaMock {
    fn name(&self) -> &'static str { "gova_mock" }
    fn capability(&self) -> Capability { Capability::GovaMock }
    fn handle(&self, _input: &[u8]) -> Result<Vec<u8>, String> {
        Ok(b"{\"authorized\":true,\"mock\":true}".to_vec())
    }
}

// ============================================================
// PROFILE â€” maps name to capability set
// ============================================================

fn profile_capabilities(profile: &str) -> Vec<Capability> {
    match profile {
        "minimal" => vec![Capability::AepeBasic, Capability::PlmeFile],
        "governance" => vec![Capability::AepeBasic, Capability::PlmeFile, Capability::GovaMock],
        _ => {
            eprintln!("XLoader: unknown profile '{}', falling back to 'minimal'", profile);
            vec![Capability::AepeBasic, Capability::PlmeFile]
        }
    }
}

// ============================================================
// XLOADER
// ============================================================

pub struct XLoader {
    modules: HashMap<Capability, Box<dyn XModule>>,
    profile: String,
}

impl XLoader {
    /// Create XLoader from profile name ("minimal" | "governance")
    pub fn new(profile: &str, ctx: &RuntimeCtx) -> Self {
        let required = profile_capabilities(profile);
        let mut modules: HashMap<Capability, Box<dyn XModule>> = HashMap::new();

        for cap in required {
            // CRD fix #1: guard against duplicate capability
            if modules.contains_key(&cap) {
                panic!("XLoader: duplicate capability registered: {:?}", cap);
            }
            let m: Box<dyn XModule> = match cap {
                Capability::AepeBasic => Box::new(AepeBasic),
                Capability::PlmeFile  => Box::new(PlmeFile::open("plme.log")),
                Capability::GovaMock  => Box::new(GovaMock),
            };
            if let Err(e) = m.on_load(ctx) {
                eprintln!("XLoader: module {} on_load warning: {}", m.name(), e);
            }
            modules.insert(cap, m);
        }

        Self { modules, profile: profile.to_string() }
    }

    /// Typed dispatch â€” ALL external calls must go through here (CRD fix #2)
    pub fn dispatch(&self, req: XRequest) -> Result<Vec<u8>, String> {
        let m = self.modules.get(&req.capability)
            .ok_or_else(|| format!("XLoader: missing capability {:?} in profile '{}'",
                req.capability, self.profile))?;
        m.handle(&req.payload)
    }

    /// Check if capability is active in this loader
    pub fn has(&self, cap: Capability) -> bool {
        self.modules.contains_key(&cap)
    }

    pub fn profile(&self) -> &str { &self.profile }

    /// List active capability names (for diagnostics)
    pub fn active_capabilities(&self) -> Vec<String> {
        let mut names: Vec<_> = self.modules.values().map(|m| m.name().to_string()).collect();
        names.sort();
        names
    }
}

// ============================================================
// CONVENIENCE HELPERS
// ============================================================

/// Compute total AEP (e) from wic + tic counts
pub fn compute_aep(wic: u64, tic: u64) -> u64 {
    wic * 10_000 + tic * 5_000_000
}

/// Log a JSON entry via PLME module
pub fn log_plme(loader: &XLoader, entry: &serde_json::Value) -> Result<(), String> {
    let req = XRequest::json(Capability::PlmeFile, entry)?;
    loader.dispatch(req)?;
    Ok(())
}

/// Check GOVA authorization (mock)
pub fn check_gova(loader: &XLoader) -> bool {
    if !loader.has(Capability::GovaMock) { return true; } // no gova = pass-through
    let req = XRequest::new(Capability::GovaMock, b"{}".to_vec());
    loader.dispatch(req)
        .ok()
        .and_then(|out| serde_json::from_slice::<serde_json::Value>(&out).ok())
        .and_then(|v| v.get("authorized").and_then(|a| a.as_bool()))
        .unwrap_or(false)
}

// ============================================================
// TESTS
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(id: &str) -> RuntimeCtx {
        RuntimeCtx { node_id: id.to_string(), profile: "test".to_string() }
    }

    #[test]
    fn minimal_profile_has_aepe_plme() {
        let loader = XLoader::new("minimal", &ctx("n1"));
        assert!(loader.has(Capability::AepeBasic));
        assert!(loader.has(Capability::PlmeFile));
        assert!(!loader.has(Capability::GovaMock));
    }

    #[test]
    fn governance_profile_has_gova() {
        let loader = XLoader::new("governance", &ctx("n1"));
        assert!(loader.has(Capability::GovaMock));
    }

    #[test]
    fn aepe_basic_correct() {
        let loader = XLoader::new("minimal", &ctx("n1"));
        let payload = serde_json::json!({"wic": 10, "tic": 2});
        let req = XRequest::json(Capability::AepeBasic, &payload).unwrap();
        let out = loader.dispatch(req).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
        // 10*10000 + 2*5000000 = 100000 + 10000000 = 10100000
        assert_eq!(v["total_e"], 10_100_000u64);
    }

    #[test]
    fn dispatch_missing_capability_errors() {
        let loader = XLoader::new("minimal", &ctx("n1"));
        let req = XRequest::new(Capability::GovaMock, b"{}".to_vec());
        assert!(loader.dispatch(req).is_err());
    }

    #[test]
    fn compute_aep_correct() {
        assert_eq!(compute_aep(10, 2), 10_100_000);
        assert_eq!(compute_aep(0, 0), 0);
        assert_eq!(compute_aep(1, 0), 10_000);
    }

    #[test]
    fn gova_mock_check() {
        let loader = XLoader::new("governance", &ctx("n1"));
        assert!(check_gova(&loader));
    }

    #[test]
    fn gova_absent_passthrough() {
        let loader = XLoader::new("minimal", &ctx("n1"));
        // minimal has no GovaMock -> pass-through = true
        assert!(check_gova(&loader));
    }

    #[test]
    fn active_capabilities_sorted() {
        let loader = XLoader::new("governance", &ctx("n1"));
        let caps = loader.active_capabilities();
        assert_eq!(caps, vec!["aepe_basic", "gova_mock", "plme_file"]);
    }

    #[test]
    fn unknown_profile_falls_back_to_minimal() {
        let loader = XLoader::new("nonexistent", &ctx("n1"));
        assert!(loader.has(Capability::AepeBasic));
        assert!(!loader.has(Capability::GovaMock));
    }
}
