//! Session integration tests.
//!
//! This module contains integration tests for all session types:
//! - P2P sessions (with struct and enum inputs)
//! - Spectator sessions
//! - SyncTest sessions (with struct and enum inputs)
//! - Macro tests for handle_requests!

// Shared test infrastructure
#[path = "common/mod.rs"]
mod common;

// Session test modules
mod sessions {
    pub mod clock_reads;
    pub mod compat;
    pub mod desync_harvest;
    #[cfg(feature = "hot-join")]
    pub mod hot_join;
    #[cfg(feature = "hot-join")]
    pub mod hot_join_mesh;
    pub mod input_delay;
    pub mod input_mismatch;
    pub mod macro_tests;
    pub mod misuse;
    pub mod p2p;
    pub mod p2p_enum;
    pub mod peer_drop;
    pub mod replay_recording;
    pub mod session_trait;
    pub mod slot_mismatch;
    pub mod spectator;
    pub mod spectator_removal;
    pub mod synctest;
    pub mod synctest_enum;
    pub mod telemetry;
}
