//! kernel/mod.rs â€” UniAreHace Kernel (Full Wiring).
//!
//! Composes:
//!   haceto (NEP + ZE + MLB) + Solva (quota) + Orchestrator (scheduling)
//!   + Gateway (FAN routing) + HTTP bridge (ingress)

pub mod runtime;

use std::sync::Arc;

use haceto::{mlb, Haceto};
use tracing::info;

use crate::{
    core::orch::Orchestrator,
    fabric::{gateway::Gateway, solva::Solva},
    types::{AreResult, KernelStatus, SolvaQuota},
};

// â”€â”€â”€ UniAreHace â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

/// ARE Execution Kernel â€” unified entry point for uni-are-hace.
pub struct UniAreHace {
    pub haceto:  Arc<Haceto>,
    pub solva:   Arc<Solva>,
    pub orch:    Arc<Orchestrator>,
    pub gateway: Arc<Gateway>,
}

impl UniAreHace {
    // â”€â”€â”€ Builders â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub fn new() -> Self { Self::with_quota(SolvaQuota::default()) }

    pub fn with_quota(quota: SolvaQuota) -> Self {
        let haceto  = Arc::new(Haceto::new());
        let solva   = Arc::new(Solva::new(quota));
        let orch    = Arc::new(Orchestrator::new(haceto.clone(), solva.clone(), None));
        let gateway = Arc::new(Gateway::new(orch.clone()));
        Self { haceto, solva, orch, gateway }
    }

    // â”€â”€â”€ NEP Registration â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub async fn register<N: haceto::nep::Nep + 'static>(&self, nep: N) {
        self.haceto.register(nep).await;
    }

    pub async fn register_arc(&self, nep: Arc<dyn haceto::nep::Nep>) {
        self.haceto.register_arc(nep).await;
    }

    pub async fn list_neps(&self) -> Vec<String> {
        self.haceto.list_neps().await
    }

    /// Register all built-in NEPs (always-on + feature-gated).
    ///
    /// Always: echo, nep.echo.v0
    /// feature=http: http.gateway (descriptor NEP, does NOT start server)
    /// feature=wasm: wasm.run
    pub async fn register_builtin_neps(&self) {
        use haceto::nep::echo::{EchoNep, EchoNepV0};
        self.register(EchoNep).await;
        self.register(EchoNepV0).await;

        // http.gateway = descriptor NEP only; actual server started in runtime.rs
        #[cfg(feature = "http")]
        {
            use haceto::nep::http::HttpGatewayNep;
            self.register(HttpGatewayNep { port: 3618 }).await;
        }

        #[cfg(feature = "wasm")]
        {
            use haceto::nep::wasm::WasmNep;
            self.register(WasmNep::new()).await;
        }
    }

    // â”€â”€â”€ Direct dispatch â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    /// Dispatch and sign the ZE proof (Task 5: ze_signed computed via sha256).
    pub async fn dispatch(
        &self,
        fan:       &str,
        authority: &str,
        payload:   Vec<u8>,
    ) -> Result<AreResult, String> {
        let (output, ze_hash) = self.haceto
            .dispatch(fan, authority, payload)
            .await?;

        let mlb_idx = mlb::height().saturating_sub(1);

        Ok(AreResult {
            fan:       fan.to_string(),
            output,
            ze_hash,
            ze_signed: None,
            mlb_idx,
        }
        .with_sign())
    }

    // â”€â”€â”€ Telemetry â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub async fn status(&self) -> KernelStatus {
        let neps                     = self.list_neps().await;
        let mlb_height               = mlb::height();
        let (dispatched, errors, qd) = self.orch_stats();
        KernelStatus {
            version:     env!("CARGO_PKG_VERSION"),
            neps,
            mlb_height,
            queue_depth: qd as usize,
            dispatched,
            errors,
        }
    }

    /// Raw stats: (dispatched, errors, queue_depth)
    pub fn orch_stats(&self) -> (u64, u64, u64) {
        self.orch.stats.snapshot()
    }

    // â”€â”€â”€ Boot helpers â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub async fn apply_canonical_rules(&self) {
        self.gateway.apply_canonical_rules().await;
    }

    pub async fn print_banner(&self) {
        let neps = self.list_neps().await;
        info!("=================================================");
        info!(" UNI-ARE-HACE v{}  â€”  ARE Execution Target", env!("CARGO_PKG_VERSION"));
        info!("=================================================");
        info!(" NEPs        : {:?}", neps);
        info!(" MLB height  : {}", mlb::height());
        info!(" Queue depth : {}", self.orch.queue_depth());
        info!("=================================================");
    }
}

impl Default for UniAreHace { fn default() -> Self { Self::new() } }
