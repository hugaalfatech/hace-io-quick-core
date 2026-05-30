//! kernel/runtime.rs — Main Event Loop + Graceful Shutdown.
//!
//! Provides the top-level `run()` function that:
//!   1. Boots the UniAreHace kernel
//!   2. Spawns the HTTP Axum server (feature=http)
//!   3. Runs an interactive CLI reactor (stdin fan:data commands)
//!   4. Handles graceful shutdown on Ctrl+C / EOF

use std::{io::BufRead, sync::Arc};

use tracing::{error, info};

use super::UniAreHace;

// ─── RunConfig ────────────────────────────────────────────────────────────────

/// Configuration for the runtime boot sequence.
#[derive(Debug, Clone)]
pub struct RunConfig {
    /// HTTP server port (feature=http).
    pub http_port: u16,
    /// Enable interactive CLI reactor on stdin.
    pub enable_cli_reactor: bool,
    /// Default authority for CLI intents.
    pub cli_authority: String,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            http_port:          3619,   // distinct from haceto's 3618
            enable_cli_reactor: true,
            cli_authority:      "HI://Sodina".to_string(),
        }
    }
}

// ─── run() ───────────────────────────────────────────────────────────────────

/// Boot and run the ARE kernel. Blocks until shutdown (Ctrl+C or EOF).
pub async fn run(kernel: Arc<UniAreHace>, cfg: RunConfig) -> anyhow::Result<()> {
    kernel.apply_canonical_rules().await;
    kernel.register_builtin_neps().await;
    kernel.print_banner().await;

    // ── HTTP server ───────────────────────────────────────────────────────────
    #[cfg(feature = "http")]
    {
        let k2   = kernel.clone();
        let gw2  = kernel.gateway.clone();
        let port = cfg.http_port;

        tokio::spawn(async move {
            if let Err(e) = crate::bridge::http::serve(port, k2, gw2).await {
                error!("[HTTP] server error: {}", e);
            }
        });
    }

    // ── CLI reactor ───────────────────────────────────────────────────────────
    if cfg.enable_cli_reactor {
        cli_reactor(kernel, cfg.cli_authority).await?;
    } else {
        tokio::signal::ctrl_c().await?;
        info!("[RUNTIME] Ctrl+C — shutting down");
    }

    Ok(())
}

// ─── CLI reactor ─────────────────────────────────────────────────────────────

/// Interactive stdin reactor.
/// Syntax: `fan:data [@authority]` | `status` | `neps` | `exit`
async fn cli_reactor(kernel: Arc<UniAreHace>, default_authority: String) -> anyhow::Result<()> {
    info!("[REACTOR] ALIVE — type 'fan:data' | 'status' | 'neps' | 'exit'");
    info!("[REACTOR] default authority: {}", default_authority);

    let stdin = std::io::stdin();

    for line in stdin.lock().lines() {
        let line = line?.trim().to_string();
        if line.is_empty() { continue; }

        match line.as_str() {
            "exit" | "quit" => { info!("[REACTOR] Shutdown."); break; }

            "status" => {
                let st = kernel.status().await;
                info!("[STATUS] neps={:?} mlb={} q={} dispatched={} errors={}",
                      st.neps, st.mlb_height, st.queue_depth, st.dispatched, st.errors);
            }

            "neps" => {
                let neps = kernel.list_neps().await;
                info!("[NEPS] {:?}", neps);
            }

            cmd => {
                // Parse: "fan:data" or "fan:data @authority"
                let (cmd_part, authority) = if let Some(pos) = cmd.rfind(" @") {
                    (&cmd[..pos], cmd[pos + 2..].to_string())
                } else {
                    (cmd, default_authority.clone())
                };

                let (fan, data) = if let Some(pos) = cmd_part.find(':') {
                    (&cmd_part[..pos], &cmd_part[pos + 1..])
                } else {
                    (cmd_part, "")
                };

                match kernel.dispatch(fan, &authority, data.as_bytes().to_vec()).await {
                    Ok(result) => info!(
                        "[OK] fan={} output={} ze={:.16} mlb=#{} signed={}",
                        result.fan,
                        String::from_utf8_lossy(&result.output),
                        result.ze_hash,
                        result.mlb_idx,
                        result.ze_signed.is_some(),
                    ),
                    Err(e) => error!("[ERR] {}", e),
                }
            }
        }
    }

    Ok(())
}
