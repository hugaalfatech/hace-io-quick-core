//! hace-io-racas â€” RACAS Gateway v1.0
//! path: t:/hace/engine/hace/io/racas/src/lib.rs
//! canon: SMF://cosda.rac.racas.v1
//!
//! RACAS = Remote Actor Call Authority Surface
//! Ingress layer for A1 (Human) actors only.
//! Transforms human intent -> Authority-bound execution.
//!
//! Principle: "Surface is just input â€” RACAS is where Authority is created"
//!
//! v1.0 supported surfaces: Web/App (AVS), IoT (via HTTP)
//! v1.0 devnet: ZES mock (no strict Ed25519), AID cache (static/LRU)
//! v1.1 (planned): Voice (WebSocket + Whisper)
//! v2.0 (future):  AR/VR display only; BCI excluded until 2028+

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};
use uuid::Uuid;

// ============================================================
// SURFACE INPUT â€” raw intent from any A1 surface
// ============================================================

/// RawInput from any supported surface
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawInput {
    pub surface:    SurfaceKind,
    pub actor_id:   String,        // AID or user identifier
    pub action:     String,
    pub payload:    serde_json::Value,
    pub zes_header: Option<String>, // Ed25519 sig (Base64); None = devnet mock
    pub trace_id:   Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceKind {
    Web,    // HTTP/WASM browser app
    Mobile, // gRPC mobile app
    Iot,    // MQTT/HTTP edge device
    Voice,  // WebRTC audio (feature=voice, v1.1)
}

impl std::fmt::Display for SurfaceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Web    => write!(f, "web"),
            Self::Mobile => write!(f, "mobile"),
            Self::Iot    => write!(f, "iot"),
            Self::Voice  => write!(f, "voice"),
        }
    }
}

// ============================================================
// NORMALIZED INTENT â€” after surface adapter
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedIntent {
    pub intent_id: String,
    pub actor_id:  String,
    pub action:    String,
    pub payload:   Vec<u8>,
    pub surface:   SurfaceKind,
    pub trace_id:  String,
}

// ============================================================
// AUTHORITY CONTEXT â€” bound after ZES verify + AID lookup
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthBoundIntent {
    pub intent_id:   String,
    pub actor_id:    String,
    pub role:        ActorRole,
    pub trust_score: u32,
    pub zes_valid:   bool,
    pub action:      String,
    pub payload:     Vec<u8>,
    pub trace_id:    String,
    pub surface:     SurfaceKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorRole {
    A1H,  // Human individual
    A1B,  // Business representative
    A1O,  // Organization representative
}

// ============================================================
// DISPATCH OUTCOME â€” RACAS pipeline result
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DispatchOutcome {
    pub intent_id:  String,
    pub success:    bool,
    pub target:     DispatchTarget,
    pub hic_cost_e: u64,     // HIC pre-charged (1,000,000 e per action)
    pub esc_id:     String,  // ESC generated for HIC cost
    pub trace_id:   String,
    pub result:     Option<serde_json::Value>,
    pub error:      Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DispatchTarget {
    Racex,   // forward to A2 agent / Made via RACEX (gRPC)
    Racin,   // forward to A3 tool via RACIN (internal)
}

// ============================================================
// RACAS ERRORS
// ============================================================

#[derive(Debug, thiserror::Error)]
pub enum RacasError {
    #[error("ZES verification failed: {0}")]
    ZesInvalid(String),

    #[error("AID not found: {0}")]
    AidNotFound(String),

    #[error("insufficient AEP: need {need}, have {have}")]
    InsufficientAep { need: u64, have: u64 },

    #[error("authority denied: {0}")]
    AuthDenied(String),

    #[error("dispatch failed: {0}")]
    DispatchFailed(String),

    #[error("surface not supported: {0}")]
    SurfaceUnsupported(String),
}

// ============================================================
// AID CACHE â€” simple LRU for actor info lookup
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorInfo {
    pub aid:         String,
    pub role:        ActorRole,
    pub trust_score: u32,
    pub aep_balance: u64,  // cached balance (invalidate on charge)
}

pub struct AidCache {
    inner: Mutex<HashMap<String, ActorInfo>>,
    capacity: usize,
}

impl AidCache {
    pub fn new(capacity: usize) -> Self {
        Self { inner: Mutex::new(HashMap::new()), capacity }
    }

    pub fn get(&self, aid: &str) -> Option<ActorInfo> {
        self.inner.lock().unwrap().get(aid).cloned()
    }

    pub fn insert(&self, info: ActorInfo) {
        let mut m = self.inner.lock().unwrap();
        if m.len() >= self.capacity {
            // simple eviction: remove first key
            if let Some(k) = m.keys().next().cloned() { m.remove(&k); }
        }
        m.insert(info.aid.clone(), info);
    }

    // devnet: seed with test actors
    pub fn seed_devnet(&self) {
        let actors = vec![
            ActorInfo { aid: "aid://devnet/user1".into(), role: ActorRole::A1H,
                trust_score: 80, aep_balance: 100_000_000 },
            ActorInfo { aid: "aid://devnet/org1".into(), role: ActorRole::A1O,
                trust_score: 90, aep_balance: 500_000_000 },
        ];
        for a in actors { self.insert(a); }
    }
}

// ============================================================
// AEPE CLIENT STUB â€” pre-charge HIC
// HIC = 1 human action = 1,000,000 AEP (e)
// ============================================================

pub const HIC_COST_E: u64 = 1_000_000;

pub struct AepeClientStub;  // devnet: in-process counter

impl AepeClientStub {
    pub fn charge_hic(&self, actor_info: &ActorInfo) -> Result<String, RacasError> {
        if actor_info.aep_balance < HIC_COST_E {
            return Err(RacasError::InsufficientAep {
                need:  HIC_COST_E,
                have:  actor_info.aep_balance,
            });
        }
        // devnet: just generate a mock ESC id
        let esc_id = format!("esc://devnet/hic/{}", Uuid::new_v4());
        info!(aid=%actor_info.aid, hic_e=HIC_COST_E, esc=%esc_id, "HIC pre-charged");
        Ok(esc_id)
    }
}

// ============================================================
// RACAS GATEWAY â€” the main engine
// ============================================================

pub struct RacasGateway {
    pub aid_cache:   Arc<AidCache>,
    pub aepe:        Arc<AepeClientStub>,
    pub devnet_mode: bool,
}

impl RacasGateway {
    pub fn new(devnet_mode: bool) -> Arc<Self> {
        let cache = Arc::new(AidCache::new(256));
        if devnet_mode { cache.seed_devnet(); }
        Arc::new(Self {
            aid_cache:   cache,
            aepe:        Arc::new(AepeClientStub),
            devnet_mode,
        })
    }

    /// Full RACAS pipeline: adapt -> normalize -> bind_authority -> precharge -> dispatch
    pub async fn process(&self, raw: RawInput) -> Result<DispatchOutcome, RacasError> {
        // Step 1: Normalize
        let intent = self.normalize(raw)?;
        let trace_id = intent.trace_id.clone();

        // Step 2: Bind authority (ZES verify + AID lookup)
        let auth = self.bind_authority(intent)?;

        // Step 3: Pre-charge HIC
        let esc_id = self.precharge_hic(&auth)?;

        // Step 4: Dispatch to RACEX/RACIN
        let target = self.resolve_target(&auth);
        let outcome = self.dispatch(auth, esc_id, target);
        Ok(outcome)
    }

    fn normalize(&self, raw: RawInput) -> Result<NormalizedIntent, RacasError> {
        // Surface-specific normalization
        let payload = match serde_json::to_vec(&raw.payload) {
            Ok(p) => p,
            Err(e) => return Err(RacasError::DispatchFailed(format!("serialize: {e}"))),
        };
        let trace_id = raw.trace_id
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        Ok(NormalizedIntent {
            intent_id: Uuid::new_v4().to_string(),
            actor_id:  raw.actor_id,
            action:    raw.action,
            payload,
            surface:   raw.surface,
            trace_id,
        })
    }

    fn bind_authority(&self, intent: NormalizedIntent) -> Result<AuthBoundIntent, RacasError> {
        // AID lookup
        let actor_info = if self.devnet_mode {
            // Devnet: auto-create actor if not found
            self.aid_cache.get(&intent.actor_id).unwrap_or_else(|| ActorInfo {
                aid: intent.actor_id.clone(),
                role: ActorRole::A1H,
                trust_score: 70,
                aep_balance: 50_000_000,
            })
        } else {
            self.aid_cache.get(&intent.actor_id)
                .ok_or_else(|| RacasError::AidNotFound(intent.actor_id.clone()))?
        };

        // ZES verify
        let zes_valid = if self.devnet_mode {
            true  // devnet: skip strict Ed25519 verification
        } else {
            self.verify_zes(intent.zes_header.as_deref(), &actor_info)
        };

        if !zes_valid && !self.devnet_mode {
            return Err(RacasError::ZesInvalid(actor_info.aid.clone()));
        }

        Ok(AuthBoundIntent {
            intent_id:   intent.intent_id,
            actor_id:    actor_info.aid,
            role:        actor_info.role,
            trust_score: actor_info.trust_score,
            zes_valid,
            action:      intent.action,
            payload:     intent.payload,
            trace_id:    intent.trace_id,
            surface:     intent.surface,
        })
    }

    fn verify_zes(&self, zes_header: Option<&str>, actor: &ActorInfo) -> bool {
        // Production: verify Ed25519 signature against actor's public key
        // v1.0: simplified hash check
        match zes_header {
            None    => false,
            Some(s) => !s.is_empty() && s.len() >= 64,
        }
    }

    fn precharge_hic(&self, auth: &AuthBoundIntent) -> Result<String, RacasError> {
        let actor_info = self.aid_cache.get(&auth.actor_id).unwrap_or(ActorInfo {
            aid: auth.actor_id.clone(), role: auth.role,
            trust_score: auth.trust_score, aep_balance: 100_000_000,
        });
        self.aepe.charge_hic(&actor_info)
    }

    fn resolve_target(&self, auth: &AuthBoundIntent) -> DispatchTarget {
        // Agents (A2G/A2R) -> RACEX; Tools (A3T) -> RACIN
        // From RACAS, all A1 actors dispatch to RACEX (which routes to Made/ME)
        DispatchTarget::Racex
    }

    fn dispatch(
        &self,
        auth:   AuthBoundIntent,
        esc_id: String,
        target: DispatchTarget,
    ) -> DispatchOutcome {
        // In production: call RACEX gRPC client or RACIN FFI
        // Devnet: return mock success result
        let result = serde_json::json!({
            "dispatched_to": format!("{:?}", target),
            "actor": auth.actor_id,
            "action": auth.action,
            "trace": auth.trace_id,
        });

        info!(
            intent=%auth.intent_id,
            actor=%auth.actor_id,
            action=%auth.action,
            target=?target,
            "RACAS dispatch ok"
        );

        DispatchOutcome {
            intent_id:  auth.intent_id,
            success:    true,
            target,
            hic_cost_e: HIC_COST_E,
            esc_id,
            trace_id:   auth.trace_id,
            result:     Some(result),
            error:      None,
        }
    }
}

// ============================================================
// AXUM HTTP HANDLER â€” Web/Mobile surface (AVS)
// ============================================================

use axum::{
    extract::State,
    http::StatusCode,
    routing::post,
    Json, Router,
};

type GatewayState = Arc<RacasGateway>;

#[derive(Deserialize)]
pub struct HttpIntentRequest {
    pub actor_id:   String,
    pub action:     String,
    pub payload:    serde_json::Value,
    pub zes_header: Option<String>,
    pub trace_id:   Option<String>,
    pub surface:    Option<String>,   // "web" | "mobile" | "iot"
}

#[derive(Serialize)]
pub struct HttpIntentResponse {
    pub intent_id:  String,
    pub success:    bool,
    pub hic_cost_e: u64,
    pub esc_id:     String,
    pub trace_id:   String,
    pub result:     Option<serde_json::Value>,
    pub error:      Option<String>,
}

async fn handle_intent(
    State(gw): State<GatewayState>,
    Json(req): Json<HttpIntentRequest>,
) -> (StatusCode, Json<HttpIntentResponse>) {
    let surface = match req.surface.as_deref() {
        Some("mobile") => SurfaceKind::Mobile,
        Some("iot")    => SurfaceKind::Iot,
        _              => SurfaceKind::Web,
    };

    let raw = RawInput {
        surface,
        actor_id:   req.actor_id,
        action:     req.action,
        payload:    req.payload,
        zes_header: req.zes_header,
        trace_id:   req.trace_id,
    };

    match gw.process(raw).await {
        Ok(out) => (StatusCode::OK, Json(HttpIntentResponse {
            intent_id:  out.intent_id,
            success:    out.success,
            hic_cost_e: out.hic_cost_e,
            esc_id:     out.esc_id,
            trace_id:   out.trace_id,
            result:     out.result,
            error:      None,
        })),
        Err(e) => {
            warn!(error=%e, "RACAS process error");
            (StatusCode::BAD_REQUEST, Json(HttpIntentResponse {
                intent_id:  String::new(),
                success:    false,
                hic_cost_e: 0,
                esc_id:     String::new(),
                trace_id:   String::new(),
                result:     None,
                error:      Some(e.to_string()),
            }))
        }
    }
}

async fn handle_health() -> Json<serde_json::Value> {
    Json(serde_json::json!({"status":"ok","service":"racas","version":"1.0"}))
}

/// Build the axum Router for RACAS HTTP server
pub fn racas_router(gateway: Arc<RacasGateway>) -> Router {
    Router::new()
        .route("/racas/intent", post(handle_intent))
        .route("/racas/health", axum::routing::get(handle_health))
        .with_state(gateway)
}

/// Start RACAS HTTP server (convenience wrapper)
pub async fn serve_racas(gateway: Arc<RacasGateway>, port: u16) -> Result<()> {
    let app = racas_router(gateway);
    let addr = format!("0.0.0.0:{port}");
    info!(addr=%addr, "RACAS gateway listening");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

// ============================================================
// TESTS
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_raw(action: &str) -> RawInput {
        RawInput {
            surface:    SurfaceKind::Web,
            actor_id:   "aid://devnet/user1".into(),
            action:     action.into(),
            payload:    serde_json::json!({"amount": 100}),
            zes_header: Some("a".repeat(64)),
            trace_id:   Some("t-001".into()),
        }
    }

    #[tokio::test]
    async fn devnet_process_ok() {
        let gw = RacasGateway::new(true);
        let out = gw.process(mock_raw("transfer")).await.unwrap();
        assert!(out.success);
        assert_eq!(out.hic_cost_e, HIC_COST_E);
        assert!(!out.esc_id.is_empty());
    }

    #[tokio::test]
    async fn trace_id_preserved() {
        let gw = RacasGateway::new(true);
        let out = gw.process(mock_raw("vote")).await.unwrap();
        assert_eq!(out.trace_id, "t-001");
    }

    #[tokio::test]
    async fn dispatch_target_is_racex() {
        let gw = RacasGateway::new(true);
        let out = gw.process(mock_raw("infer")).await.unwrap();
        assert_eq!(out.target, DispatchTarget::Racex);
    }

    #[test]
    fn hic_cost_correct() {
        assert_eq!(HIC_COST_E, 1_000_000);
    }

    #[test]
    fn aid_cache_seeded() {
        let gw = RacasGateway::new(true);
        let actor = gw.aid_cache.get("aid://devnet/user1");
        assert!(actor.is_some());
        assert_eq!(actor.unwrap().role, ActorRole::A1H);
    }
}
