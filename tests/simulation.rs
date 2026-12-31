//! Deterministic whole-mesh simulation tests (DST).
//!
//! FoundationDB/TigerBeetle-style simulation testing for Fortress Rollback:
//! N real P2P sessions run in one process over a seeded, virtual-time
//! simulated network ([`common::sim_net::SimNet`]), driven by materialized
//! fault schedules and checked by a global invariant oracle (confirmed-prefix
//! agreement, state agreement, in-band desync cross-check, liveness).
//!
//! Every failure reproduces from `(seed, SimConfig)` — see the
//! `FORTRESS_SIM_REPRO` line printed on failure.

// Allow test-specific patterns that are appropriate for test code
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::ip_constant
)]

// Shared test infrastructure
#[path = "common/mod.rs"]
mod common;

// Simulation test modules
mod simulation {
    pub mod baseline_sweep;
    pub mod census;
    #[cfg(feature = "trace-validation")]
    pub mod coordinated_drop_trace_validation;
    pub mod corpus_replay;
    pub mod differential;
    pub mod false_removal;
    pub mod feel_scorecard;
    pub mod fleet;
    pub mod harness;
    pub mod input_lie;
    pub mod long_links;
    pub mod pacing;
    pub mod pacing_cliff;
    pub mod partition_sweep;
    pub mod removal_lie;
    pub mod sometimes_state;
    #[cfg(feature = "trace-validation")]
    pub mod trace_validation;
    pub mod withheld_input;
    #[cfg(feature = "hot-join")]
    pub mod withheld_join;
}
