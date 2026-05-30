// uni-are-hace binary — ARE Execution Target entry point.
//
// Pipeline: HTTP → NEP → WASM → ZE → MLB (canon CAEM/FED/IPO+PEG)
//
// Modes:
//   uni-are-hace                      → HTTP server + CLI reactor (default)
//   uni-are-hace --port N             → HTTP on port N
//   uni-are-hace --no-cli             → HTTP only (no stdin reactor)
//   uni-are-hace --status             → print status and exit
//   uni-are-hace dispatch <fan> <data> [authority] → single CLI dispatch

use std::sync::Arc;
use tracing_subscriber::{fmt, EnvFilter};

use uni_are_hace::{
    kernel::{runtime::RunConfig, UniAreHace},
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // ── Tracing setup ─────────────────────────────────────────────────────────
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info"));
    fmt().with_env_filter(filter).init();

    let args: Vec<String> = std::env::args().collect();
    let flag = args.get(1).map(|s| s.as_str()).unwrap_or("");

    // ── Build kernel ──────────────────────────────────────────────────────────
    let kernel = Arc::new(UniAreHace::new());
    kernel.apply_canonical_rules().await;
    kernel.register_builtin_neps().await;
    kernel.print_banner().await;

    match flag {
        // ── Status ────────────────────────────────────────────────────────────
        "--status" => {
            let st = kernel.status().await;
            println!("kernel=OK  neps={:?}  mlb={}  dispatched={}  errors={}",
                     st.neps, st.mlb_height, st.dispatched, st.errors);
        }

        // ── Single CLI dispatch ───────────────────────────────────────────────
        "dispatch" if args.len() >= 4 => {
            let fan       = &args[2];
            let data      = args[3].as_bytes().to_vec();
            let authority = args.get(4).cloned().unwrap_or_else(|| "HI://Sodina".to_string());

            match kernel.dispatch(fan, &authority, data).await {
                Ok(r) => {
                    println!("OK  output : {}", String::from_utf8_lossy(&r.output));
                    println!("    ze     : {}", r.ze_hash);
                    println!("    mlb #  : {}", r.mlb_idx);
                }
                Err(e) => eprintln!("ERR {}", e),
            }
        }

        // ── HTTP + Reactor (default) ───────────────────────────────────────────
        _ => {
            let port    = parse_port(&args);
            let no_cli  = args.iter().any(|a| a == "--no-cli");

            let cfg = RunConfig {
                http_port:          port,
                enable_cli_reactor: !no_cli,
                cli_authority:      "HI://Sodina".to_string(),
            };

            uni_are_hace::kernel::runtime::run(kernel, cfg).await?;
        }
    }

    Ok(())
}

fn parse_port(args: &[String]) -> u16 {
    args.windows(2)
        .find(|w| w[0] == "--port")
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(3619)
}
