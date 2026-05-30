//! tests/e2e_mna.rs â€” End-to-End integration tests.
//!
//! Full pipeline:
//!   UniAreHace::dispatch() â†’ haceto â†’ NEP â†’ AreResult (ze_hash + ze_signed)
//!     â†’ ShardProof (sepi_root) â†’ ZeAggregator â†’ MnaCore â†’ EpochFinality
//!
//! Tests:
//!   T01 â€” dispatch produces valid AreResult (ze_hash non-empty + ze_signed set)
//!   T02 â€” AreResult â†’ ShardProof â†’ SingleNodeMna â†’ EpochFinality
//!   T03 â€” multi-epoch sequential (4 epochs)
//!   T04 â€” multi-shard single epoch (3 shards, min_shards=3)
//!   T05 â€” RAC ZE verify roundtrip + sepi_root determinism
//!   T06 â€” DynamicShardMap HariaCoordinator sync_assignments
//!   T07 â€” ChannelRacTransport two-node packet exchange
//!   T08 â€” BinaryHeap priority scheduler ordering
//!   T09 â€” Solva quota allow/deny
//!   T10 â€” Merkle root properties (empty / single / order-sensitive)

use std::{collections::BinaryHeap, sync::Arc};

use uni_are_hace::{
    // Kernel
    UniAreHace,
    // Types
    AreIntent, AreResult, ScheduledIntent, SolvaQuota,
    // MNA
    ShardProof, ZeAggregator, SingleNodeMna, compute_merkle_root, compute_sepi_root,
    // RAC
    ShardMap, ShardId, select_shard, compute_ze_hash, verify_ze_hash,
    RacAdapter, RacPacket, RacError,
    // Transport
    ChannelRacTransport, InMemoryRacTransport,
    // Solva
    Solva,
};

use uni_are_hace::rac::shard::{
    local_dynamic_map, haria_dynamic_map, DynamicShardMap, HariaCoordinator,
};
use uni_are_hace::rac::adapter::RacTransport;

// â”€â”€â”€ Shared helpers â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

/// Boot a kernel with builtin NEPs (echo + nep.echo.v0 + http.gateway).
/// Does NOT start HTTP server (HttpGatewayNep is descriptor-only).
async fn test_kernel() -> Arc<UniAreHace> {
    let kernel = Arc::new(UniAreHace::new());
    kernel.register_builtin_neps().await;
    kernel
}

fn make_proof_raw(shard_id: u32, seed: u8, epoch: u64) -> ShardProof {
    ShardProof::from_raw(shard_id, [seed; 32], [seed; 32], epoch)
}

// â”€â”€â”€ T01 â€” dispatch produces valid AreResult â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[tokio::test]
async fn t01_dispatch_produces_valid_result() {
    let kernel = test_kernel().await;

    let result = kernel
        .dispatch("echo", "HI://Sodina", b"hello world".to_vec())
        .await
        .expect("dispatch should succeed");

    // ze_hash: non-empty hex
    assert!(!result.ze_hash.is_empty(), "ze_hash must not be empty");
    assert!(
        result.ze_hash.len() >= 8,
        "ze_hash should be a long hex string, got: {}",
        result.ze_hash
    );

    // ze_signed (Task 5): must be set and verify
    assert!(result.ze_signed.is_some(), "ze_signed must be Some after with_sign()");
    assert!(result.verify_sign(), "ze_signed verification must pass");

    // output: echo contains input
    let out = String::from_utf8_lossy(&result.output);
    assert!(out.contains("hello world"), "echo output should contain input, got: {}", out);

    // mlb_idx: u64 (can be 0 on first run)
    let _ = result.mlb_idx;

    println!("[T01] OK fan={} ze={:.16}.. mlb=#{} signed={}",
             result.fan, result.ze_hash, result.mlb_idx, result.ze_signed.is_some());
}

// â”€â”€â”€ T02 â€” AreResult â†’ ShardProof â†’ MNA â†’ EpochFinality â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[tokio::test]
async fn t02_dispatch_to_mna_epoch_finality() {
    let kernel = test_kernel().await;

    let result = kernel
        .dispatch("echo", "HI://Sodina", b"mna-test".to_vec())
        .await
        .expect("dispatch failed");

    // Build ShardProof using sepi_root formula (Task 3)
    let proof = ShardProof::from_execution(0, &result.ze_hash, &result.output, 1);

    assert_ne!(proof.sepi_root, [0u8; 32], "sepi_root must not be zero");
    assert_ne!(proof.ze_hash,   [0u8; 32], "ze_hash must not be zero");

    // MNA epoch close
    let mut mna = SingleNodeMna::single_node(1, 1);
    mna.submit_shard(proof);
    let fin = mna.close_and_finalize(1).expect("finality should be Some");

    assert!(fin.is_approved(),             "epoch should be approved");
    assert_eq!(fin.epoch, 1,              "epoch number should match");
    assert_ne!(fin.root_hash, [0u8; 32], "root_hash must not be zero");
    assert_eq!(mna.latest_root(), Some(fin.root_hash));

    println!("[T02] OK epoch=1 approved={} root={:02x}{:02x}{:02x}{:02x}...",
             fin.is_approved(),
             fin.root_hash[0], fin.root_hash[1],
             fin.root_hash[2], fin.root_hash[3]);
}

// â”€â”€â”€ T03 â€” Multi-epoch sequential finality â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[tokio::test]
async fn t03_multi_epoch_sequential() {
    let kernel  = test_kernel().await;
    let mut mna = SingleNodeMna::single_node(0xABC, 1);

    for epoch in 1u64..=4 {
        let result = kernel
            .dispatch("echo", "HI://Sodina", format!("epoch-{}", epoch).as_bytes().to_vec())
            .await
            .expect("dispatch failed");

        let proof = ShardProof::from_execution(0, &result.ze_hash, &result.output, epoch);
        mna.submit_shard(proof);

        let fin = mna.close_and_finalize(epoch).expect("finality expected");
        assert!(fin.is_approved(), "epoch {} should be approved", epoch);
        assert_eq!(fin.epoch, epoch);
    }

    assert_eq!(mna.stats().epochs_finalized, 4);
    assert_eq!(mna.stats().total_shards,     4);
    assert!(mna.latest_root().is_some());

    println!("[T03] OK 4 sequential epochs finalized");
}

// â”€â”€â”€ T04 â€” Multi-shard single epoch â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[tokio::test]
async fn t04_multi_shard_single_epoch() {
    let kernel  = test_kernel().await;
    let mut mna = SingleNodeMna::single_node(1, 3);

    for shard_id in 0u32..3 {
        let result = kernel
            .dispatch("echo", "HI://Sodina", format!("shard-{}", shard_id).as_bytes().to_vec())
            .await
            .expect("dispatch failed");

        let proof = ShardProof::from_execution(shard_id, &result.ze_hash, &result.output, 1);
        mna.submit_shard(proof);
    }

    let fin = mna.close_and_finalize(1).expect("3-shard finality expected");
    assert!(fin.is_approved());
    assert_eq!(fin.epoch, 1);
    assert_ne!(fin.root_hash, [0u8; 32]);
    assert_eq!(mna.latest_root(), Some(fin.root_hash));

    println!("[T04] OK 3-shard epoch finalized root={:02x}{:02x}...",
             fin.root_hash[0], fin.root_hash[1]);
}

// â”€â”€â”€ T05 â€” RAC ZE verify + sepi_root determinism â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[test]
fn t05_rac_ze_verify_and_sepi() {
    let output  = b"canonical execution output";
    let ze_hash = compute_ze_hash(output);

    // ZE roundtrip
    assert!(verify_ze_hash(output, &ze_hash),      "valid output must verify");
    assert!(!verify_ze_hash(b"tampered", &ze_hash), "tampered must fail");

    // sepi_root
    let out_hash = compute_ze_hash(output);   // blake3(output)
    let sepi1    = compute_sepi_root(&ze_hash, &out_hash);
    let sepi2    = compute_sepi_root(&ze_hash, &out_hash);
    assert_eq!(sepi1, sepi2,           "sepi_root must be deterministic");
    assert_ne!(sepi1, ze_hash,         "sepi_root != ze_hash");
    assert_ne!(sepi1, [0u8; 32],       "sepi_root must not be zero");

    // Different inputs â†’ different sepi_root
    let ze2   = [0xFF_u8; 32];
    let sepi3 = compute_sepi_root(&ze2, &out_hash);
    assert_ne!(sepi1, sepi3, "different ze â†’ different sepi");

    println!("[T05] OK ze_verify + sepi_root deterministic");
}

// â”€â”€â”€ T06 â€” DynamicShardMap HariaCoordinator â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[test]
fn t06_dynamic_shard_map_haria_sync() {
    let mut map = haria_dynamic_map(8, "node-0");

    // Initially all local
    for i in 0u32..8 { assert!(map.is_local(i), "shard {} should be local", i); }

    // Sync remote assignments
    map.coordinator.sync_assignments(vec![
        (4, "node-1".to_string()),
        (5, "node-1".to_string()),
        (6, "node-2".to_string()),
        (7, "node-2".to_string()),
    ]);

    assert!(map.is_local(0), "shard 0 still local");
    assert!(map.is_local(3), "shard 3 still local");
    assert!(!map.is_local(4), "shard 4 â†’ node-1");
    assert!(!map.is_local(7), "shard 7 â†’ node-2");

    // Shard selection deterministic
    let s1 = select_shard("echo", "HI://Sodina", 8);
    let s2 = select_shard("echo", "HI://Sodina", 8);
    assert_eq!(s1, s2);
    assert!(s1 < 8);

    println!("[T06] OK DynamicShardMap haria sync, echoâ†’shard={}", s1);
}

// â”€â”€â”€ T07 â€” ChannelRacTransport two-node exchange â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[test]
fn t07_channel_transport_two_nodes() {
    let (node_a, node_b) = ChannelRacTransport::linked_pair("alpha", "beta");

    let pkt = RacPacket {
        execution_id: 42,
        shard_id:     3,
        fan:          "echo".into(),
        authority:    "HI://Sodina".into(),
        payload:      b"cross-node".to_vec(),
        ze_hash:      Some([0xDE; 32]),
        result:       Some(b"result".to_vec()),
        source_node:  "alpha".into(),
        ara_mask:     0b11,
    };

    // alpha â†’ beta
    node_a.send("beta", pkt.clone()).expect("alphaâ†’beta send");
    let recv_b = node_b.try_recv().expect("beta should receive");
    assert_eq!(recv_b.fan,          "echo");
    assert_eq!(recv_b.execution_id, 42);
    assert_eq!(recv_b.ze_hash,      Some([0xDE; 32]));

    // beta â†’ alpha (response)
    let resp = RacPacket { source_node: "beta".into(), ..pkt };
    node_b.send("alpha", resp).expect("betaâ†’alpha send");
    let recv_a = node_a.try_recv().expect("alpha should receive response");
    assert_eq!(recv_a.source_node, "beta");

    // Unknown peer â†’ NodeUnreachable
    let orphan = ChannelRacTransport::new("orphan");
    let err = orphan.send("ghost", RacPacket {
        execution_id: 0, shard_id: 0, fan: "x".into(), authority: "x".into(),
        payload: vec![], ze_hash: None, result: None, source_node: "orphan".into(), ara_mask: 0,
    });
    assert_eq!(err, Err(RacError::NodeUnreachable));

    println!("[T07] OK ChannelRacTransport two-node exchange");
}

// â”€â”€â”€ T08 â€” BinaryHeap priority scheduler ordering â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[tokio::test]
async fn t08_priority_scheduler_ordering() {
    let make = |fan: &str, priority: u8, ts: i64, seq: u64| {
        ScheduledIntent::new(
            AreIntent { fan: fan.to_string(), data: "x".into(),
                        authority: "HI://test".into(), priority, timestamp_ms: ts },
            seq,
        )
    };

    let mut heap: BinaryHeap<ScheduledIntent> = BinaryHeap::new();
    heap.push(make("low",    5,  1000, 0));
    heap.push(make("high",  50,  1000, 1));
    heap.push(make("urgent",90,  1000, 2));
    heap.push(make("medium",20,  1000, 3));
    // Same priority as high, higher seq â†’ lower priority among equals
    heap.push(make("high2", 50,  2000, 4));  // same prio, later ts â†’ lower
    heap.push(make("high3", 50,   500, 5));  // same prio, earlier ts â†’ higher

    let order: Vec<String> = std::iter::from_fn(|| heap.pop())
        .map(|si| si.intent.fan)
        .collect();

    // Rule: higher priority first â†’ urgent(90) before high(50) before medium(20) before low(5)
    let urgent_pos = order.iter().position(|f| f == "urgent").unwrap();
    let low_pos    = order.iter().position(|f| f == "low").unwrap();
    let medium_pos = order.iter().position(|f| f == "medium").unwrap();

    assert!(urgent_pos < low_pos,    "urgent before low");
    assert!(urgent_pos < medium_pos, "urgent before medium");
    assert!(medium_pos < low_pos,    "medium before low");

    // Among same priority: earlier ts first (high3 ts=500 before high ts=1000 before high2 ts=2000)
    let h3_pos  = order.iter().position(|f| f == "high3").unwrap();
    let h_pos   = order.iter().position(|f| f == "high").unwrap();
    let h2_pos  = order.iter().position(|f| f == "high2").unwrap();
    assert!(h3_pos < h_pos,  "earlier ts first within same priority");
    assert!(h_pos  < h2_pos, "same priority, ts ordering");

    println!("[T08] OK priority order verified: {:?}", order);
}

// â”€â”€â”€ T09 â€” Solva quota enforcement â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[test]
fn t09_solva_quota_enforcement() {
    // Unlimited quota: always allow
    let solva_unlimited = Solva::new(SolvaQuota {
        max_concurrent:  0,
        fuel_limit:      0,
        max_queue_depth: 0,
    });
    assert!(solva_unlimited.allow("HI://any", "echo"), "unlimited should allow");

    // max_concurrent=0 means unlimited
    let solva_default = Solva::new(SolvaQuota::default());
    assert!(solva_default.allow("HI://Sodina", "echo"),   "default should allow echo");
    assert!(solva_default.allow("HI://Sodina", "wasm.run"), "default should allow wasm.run");

    println!("[T09] OK Solva quota enforcement");
}

// â”€â”€â”€ T10 â€” Merkle root properties â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[test]
fn t10_merkle_root_properties() {
    // Empty = zero hash
    assert_eq!(compute_merkle_root(&[]), [0u8; 32], "empty â†’ zero root");

    // Single leaf = leaf itself
    let leaf = [0x42u8; 32];
    assert_eq!(compute_merkle_root(&[leaf]), leaf, "single leaf = leaf");

    // Two leaves: deterministic
    let leaves2 = vec![[0x01u8; 32], [0x02u8; 32]];
    let r1 = compute_merkle_root(&leaves2);
    let r2 = compute_merkle_root(&leaves2);
    assert_eq!(r1, r2, "deterministic");
    assert_ne!(r1, [0u8; 32], "non-zero root");

    // Three leaves: deterministic
    let leaves3 = vec![[0x11u8; 32], [0x22u8; 32], [0x33u8; 32]];
    let r3a = compute_merkle_root(&leaves3);
    let r3b = compute_merkle_root(&leaves3);
    assert_eq!(r3a, r3b);

    // Order-sensitive
    let mut rev = leaves3.clone();
    rev.reverse();
    let r_rev = compute_merkle_root(&rev);
    assert_ne!(r3a, r_rev, "different order â†’ different root");

    // ZeAggregator produces same root as direct Merkle call
    let mut agg = ZeAggregator::new(3);
    agg.submit(ShardProof::from_raw(0, [0x11u8; 32], [0x11u8; 32], 99));
    agg.submit(ShardProof::from_raw(1, [0x22u8; 32], [0x22u8; 32], 99));
    agg.submit(ShardProof::from_raw(2, [0x33u8; 32], [0x33u8; 32], 99));
    let agg_result = agg.try_aggregate(99).unwrap();
    assert_eq!(agg_result.root_hash, r3a,
               "aggregator root must match direct Merkle call");
    assert!(agg_result.verify(), "AggregatedProof.verify() must pass");

    println!("[T10] OK Merkle root properties verified");
}
