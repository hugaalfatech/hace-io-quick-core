//! core/orch.rs — Multi-intent Priority Scheduler + Orchestrator.
//!
//! Canon: Living Unicore — deterministic multi-intent execution fabric.
//!
//! Design:
//!   - tokio::sync::mpsc channel for intent submission (N producers)
//!   - BinaryHeap<ScheduledIntent> for priority scheduling (canonical order)
//!   - Single drain loop: no async recursion, no busy-poll
//!   - Integrates with haceto::Haceto for NEP + ZE + MLB
//!   - Solva enforces fuel quota before each dispatch
//!
//! Pipeline per tick:
//!   pop(ScheduledIntent) → DIM lock → Solva check
//!     → haceto.dispatch(fan, authority, payload)
//!     → ZE + MLB (inside haceto) → release DIM → emit result

use std::{
    collections::BinaryHeap,
    sync::{
        atomic::{AtomicU64, Ordering as AOrdering},
        Arc,
    },
};

use chrono::Utc;
use haceto::Haceto;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use crate::{
    core::context::new_slot,
    fabric::solva::Solva,
    types::{AreIntent, AreResult, ScheduledIntent},
};

// ─── Constants ────────────────────────────────────────────────────────────────

const CHANNEL_CAP: usize = 1_024;

// ─── OrchestratorStats ────────────────────────────────────────────────────────

#[derive(Debug, Default)]
pub struct OrchestratorStats {
    pub dispatched:  AtomicU64,
    pub errors:      AtomicU64,
    pub queue_depth: AtomicU64,
}

impl OrchestratorStats {
    pub fn inc_dispatched(&self) { self.dispatched.fetch_add(1, AOrdering::Relaxed); }
    pub fn inc_errors(&self)     { self.errors.fetch_add(1, AOrdering::Relaxed); }
    pub fn set_depth(&self, n: u64) { self.queue_depth.store(n, AOrdering::Relaxed); }

    pub fn snapshot(&self) -> (u64, u64, u64) {
        (
            self.dispatched.load(AOrdering::Relaxed),
            self.errors.load(AOrdering::Relaxed),
            self.queue_depth.load(AOrdering::Relaxed),
        )
    }
}

// ─── Orchestrator ─────────────────────────────────────────────────────────────

/// Multi-intent priority scheduler + execution coordinator.
///
/// Producers submit `AreIntent` via `submit()`.
/// A background tokio task drains the BinaryHeap in priority order,
/// acquires DIM context, checks Solva quota, then delegates to haceto.
pub struct Orchestrator {
    tx:     mpsc::Sender<ScheduledIntent>,
    seq:    Arc<AtomicU64>,
    pub stats: Arc<OrchestratorStats>,
    haceto: Arc<Haceto>,
}

impl Orchestrator {
    /// Create a new Orchestrator and spawn the background drain loop.
    pub fn new(
        haceto:    Arc<Haceto>,
        solva:     Arc<Solva>,
        result_tx: Option<mpsc::Sender<AreResult>>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<ScheduledIntent>(CHANNEL_CAP);
        let stats    = Arc::new(OrchestratorStats::default());

        tokio::spawn(Self::drain_loop(
            rx,
            haceto.clone(),
            solva,
            stats.clone(),
            result_tx,
        ));

        Self {
            tx,
            seq: Arc::new(AtomicU64::new(0)),
            stats,
            haceto,
        }
    }

    // ─── Public API ───────────────────────────────────────────────────────────

    /// Submit an intent for fire-and-forget scheduled execution.
    pub async fn submit(&self, mut intent: AreIntent) -> Result<u64, String> {
        if intent.timestamp_ms == 0 {
            intent.timestamp_ms = Utc::now().timestamp_millis();
        }
        let seq = self.seq.fetch_add(1, AOrdering::Relaxed);
        let si  = ScheduledIntent::new(intent, seq);
        self.tx.send(si).await.map_err(|e| format!("ORCH_FULL: {}", e))?;
        Ok(seq)
    }

    /// Direct dispatch (bypasses queue) — used for synchronous HTTP /dispatch.
    pub async fn submit_await(&self, intent: AreIntent) -> Result<AreResult, String> {
        let fan       = intent.fan.clone();
        let authority = intent.authority.clone();
        let data      = intent.data.as_bytes().to_vec();

        let (output, ze_hash) = self.haceto
            .dispatch(&fan, &authority, data)
            .await
            .map_err(|e| format!("DISPATCH_ERR: {}", e))?;

        let mlb_idx = haceto::mlb::height().saturating_sub(1);
        self.stats.inc_dispatched();

        Ok(AreResult { fan, output, ze_hash, ze_signed: None, mlb_idx })
    }

    pub fn sender(&self) -> mpsc::Sender<ScheduledIntent> { self.tx.clone() }

    pub fn queue_depth(&self) -> u64 {
        self.stats.queue_depth.load(AOrdering::Relaxed)
    }

    // ─── Drain Loop ───────────────────────────────────────────────────────────

    async fn drain_loop(
        mut rx:    mpsc::Receiver<ScheduledIntent>,
        haceto:    Arc<Haceto>,
        solva:     Arc<Solva>,
        stats:     Arc<OrchestratorStats>,
        result_tx: Option<mpsc::Sender<AreResult>>,
    ) {
        let mut heap: BinaryHeap<ScheduledIntent> = BinaryHeap::new();
        info!("[ORCH] drain_loop started");

        loop {
            // ── 1. Non-blocking drain into heap ──────────────────────────────
            loop {
                match rx.try_recv() {
                    Ok(si) => {
                        debug!("[ORCH] queued fan={} prio={} seq={}",
                               si.intent.fan, si.intent.priority, si.seq);
                        heap.push(si);
                    }
                    Err(mpsc::error::TryRecvError::Empty) => break,
                    Err(mpsc::error::TryRecvError::Disconnected) => {
                        info!("[ORCH] channel disconnected — draining");
                        while let Some(si) = heap.pop() {
                            Self::execute_one(&haceto, &solva, &stats, &result_tx, si).await;
                        }
                        info!("[ORCH] drain_loop exit");
                        return;
                    }
                }
            }

            stats.set_depth(heap.len() as u64);

            // ── 2. Execute highest-priority item ─────────────────────────────
            if let Some(si) = heap.pop() {
                Self::execute_one(&haceto, &solva, &stats, &result_tx, si).await;
                stats.set_depth(heap.len() as u64);
            } else {
                // ── 3. Heap empty — await (no busy-poll) ─────────────────────
                match rx.recv().await {
                    Some(si) => {
                        debug!("[ORCH] woke fan={} prio={}", si.intent.fan, si.intent.priority);
                        heap.push(si);
                    }
                    None => {
                        info!("[ORCH] channel closed — exit");
                        return;
                    }
                }
            }
        }
    }

    /// Execute one intent: Solva check → DIM lock → haceto.dispatch() → result.
    async fn execute_one(
        haceto:    &Arc<Haceto>,
        solva:     &Arc<Solva>,
        stats:     &Arc<OrchestratorStats>,
        result_tx: &Option<mpsc::Sender<AreResult>>,
        si:        ScheduledIntent,
    ) {
        let fan       = &si.intent.fan;
        let authority = &si.intent.authority;

        // ── Solva fuel check ─────────────────────────────────────────────────
        if !solva.allow(authority, fan) {
            warn!("[ORCH] SOLVA_DENIED auth={} fan={}", authority, fan);
            stats.inc_errors();
            return;
        }

        // ── DIM context lock ─────────────────────────────────────────────────
        let slot    = new_slot(authority, fan);
        let mut ctx = slot.lock().await;
        ctx.lock();

        debug!("[ORCH] executing fan={} auth={} seq={}", fan, authority, si.seq);

        // ── haceto dispatch ──────────────────────────────────────────────────
        let payload = si.intent.data.as_bytes().to_vec();
        match haceto.dispatch(fan, authority, payload).await {
            Ok((output, ze_hash)) => {
                let mlb_idx = haceto::mlb::height().saturating_sub(1);
                stats.inc_dispatched();

                let result = AreResult {
                    fan:       fan.clone(),
                    output,
                    ze_hash:   ze_hash.clone(),
                    ze_signed: None,
                    mlb_idx,
                };
                debug!("[ORCH] OK fan={} ze={:.16} mlb=#{}", fan, ze_hash, mlb_idx);

                if let Some(tx) = result_tx {
                    let _ = tx.send(result).await;
                }
            }
            Err(e) => {
                error!("[ORCH] ERR fan={} — {}", fan, e);
                stats.inc_errors();
            }
        }

        ctx.release();
    }
}
