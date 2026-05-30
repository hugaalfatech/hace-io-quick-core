//! bridge/http.rs â€” HTTP â†’ Intent Bridge (Axum).
//!
//! POST /dispatch   â†’ synchronous dispatch, returns AreResult as JSON
//! POST /submit     â†’ fire-and-forget, returns seq number
//! GET  /status     â†’ kernel telemetry
//! GET  /neps       â†’ registered NEP list
//! GET  /health     â†’ liveness probe

#[cfg(feature = "http")]
pub mod inner {
    use std::sync::Arc;

    use axum::{
        extract::{Json, State},
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::{get, post},
        Router,
    };
    use serde::{Deserialize, Serialize};
    use tower_http::cors::CorsLayer;
    use tracing::info;

    use crate::{fabric::gateway::Gateway, kernel::UniAreHace, types::AreIntent};

    // â”€â”€â”€ DTOs â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    #[derive(Debug, Deserialize)]
    pub struct DispatchRequest {
        pub fan:       String,
        pub data:      Option<String>,
        pub authority: Option<String>,
        pub priority:  Option<u8>,
    }

    #[derive(Debug, Serialize)]
    pub struct DispatchResponse {
        pub fan:           String,
        pub output:        String,
        pub ze_hash:       String,
        /// sha256(ze_hash_bytes || mlb_idx_le) â€” Task 5 fingerprint.
        pub ze_signed_hex: Option<String>,
        pub mlb_idx:       u64,
    }

    #[derive(Debug, Deserialize)]
    pub struct SubmitRequest {
        pub fan:       String,
        pub data:      Option<String>,
        pub authority: Option<String>,
        pub priority:  Option<u8>,
    }

    #[derive(Debug, Serialize)]
    pub struct SubmitResponse { pub seq: u64 }

    #[derive(Debug, Serialize)]
    pub struct StatusResponse {
        pub version:     &'static str,
        pub neps:        Vec<String>,
        pub mlb_height:  u64,
        pub queue_depth: u64,
        pub dispatched:  u64,
        pub errors:      u64,
    }

    #[derive(Debug, Serialize)]
    pub struct ErrorResponse { pub error: String }

    // â”€â”€â”€ AppState â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    #[derive(Clone)]
    pub struct AppState {
        pub kernel:  Arc<UniAreHace>,
        pub gateway: Arc<Gateway>,
    }

    // â”€â”€â”€ Handlers â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    async fn handle_dispatch(
        State(state): State<AppState>,
        headers:      HeaderMap,
        Json(req):    Json<DispatchRequest>,
    ) -> impl IntoResponse {
        let authority = authority_from(&req.authority, &headers);
        let intent = AreIntent {
            fan:          req.fan,
            data:         req.data.unwrap_or_default(),
            authority,
            priority:     req.priority.unwrap_or(10),
            timestamp_ms: 0,
        };

        match state.gateway.ingest_await(intent).await {
            Ok(result) => {
                let ze_signed_hex = result.ze_signed.map(hex_encode);
                let resp = DispatchResponse {
                    fan:     result.fan,
                    output:  String::from_utf8_lossy(&result.output).to_string(),
                    ze_hash: result.ze_hash,
                    ze_signed_hex,
                    mlb_idx: result.mlb_idx,
                };
                (StatusCode::OK, Json(serde_json::json!(resp))).into_response()
            }
            Err(e) => (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!(ErrorResponse { error: e })),
            )
                .into_response(),
        }
    }

    async fn handle_submit(
        State(state): State<AppState>,
        headers:      HeaderMap,
        Json(req):    Json<SubmitRequest>,
    ) -> impl IntoResponse {
        let authority = authority_from(&req.authority, &headers);
        let intent = AreIntent {
            fan:          req.fan,
            data:         req.data.unwrap_or_default(),
            authority,
            priority:     req.priority.unwrap_or(10),
            timestamp_ms: 0,
        };
        match state.gateway.ingest(intent).await {
            Ok(seq) => (StatusCode::ACCEPTED,
                        Json(serde_json::json!(SubmitResponse { seq }))).into_response(),
            Err(e)  => (StatusCode::BAD_REQUEST,
                        Json(serde_json::json!(ErrorResponse { error: e }))).into_response(),
        }
    }

    async fn handle_status(State(state): State<AppState>) -> impl IntoResponse {
        let neps                       = state.kernel.list_neps().await;
        let mlb_height                 = haceto::mlb::height();
        let (dispatched, errors, qd)   = state.kernel.orch_stats();
        let resp = StatusResponse {
            version: env!("CARGO_PKG_VERSION"),
            neps,
            mlb_height,
            queue_depth: qd,
            dispatched,
            errors,
        };
        (StatusCode::OK, Json(resp)).into_response()
    }

    async fn handle_neps(State(state): State<AppState>) -> impl IntoResponse {
        (StatusCode::OK, Json(state.kernel.list_neps().await)).into_response()
    }

    async fn handle_health() -> impl IntoResponse { (StatusCode::OK, "OK") }

    // â”€â”€â”€ Router â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub fn build_router(kernel: Arc<UniAreHace>, gateway: Arc<Gateway>) -> Router {
        let state = AppState { kernel, gateway };
        Router::new()
            .route("/dispatch", post(handle_dispatch))
            .route("/submit",   post(handle_submit))
            .route("/status",   get(handle_status))
            .route("/neps",     get(handle_neps))
            .route("/health",   get(handle_health))
            .layer(CorsLayer::permissive())
            .with_state(state)
    }

    // â”€â”€â”€ Server â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub async fn serve(
        port:    u16,
        kernel:  Arc<UniAreHace>,
        gateway: Arc<Gateway>,
    ) -> anyhow::Result<()> {
        let addr     = format!("0.0.0.0:{}", port);
        let listener = tokio::net::TcpListener::bind(&addr).await?;
        info!("[HTTP] uni-are-hace listening on http://{}", addr);
        info!("[HTTP] POST /dispatch | POST /submit | GET /status | GET /neps | GET /health");
        axum::serve(listener, build_router(kernel, gateway)).await?;
        Ok(())
    }

    // â”€â”€â”€ Helpers â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    fn authority_from(body_auth: &Option<String>, headers: &HeaderMap) -> String {
        if let Some(a) = body_auth { if !a.is_empty() { return a.clone(); } }
        if let Some(v) = headers.get("x-authority") {
            if let Ok(s) = v.to_str() { return s.to_string(); }
        }
        "HI://Sodina".to_string()
    }

    fn hex_encode(bytes: [u8; 32]) -> String {
        bytes.iter().map(|b| format!("{:02x}", b)).collect()
    }
}

// â”€â”€â”€ Re-exports â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
#[cfg(feature = "http")]
pub use inner::{build_router, serve, AppState, DispatchRequest, DispatchResponse};
