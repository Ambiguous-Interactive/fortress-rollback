use super::*;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

struct TestConfig;

impl Config for TestConfig {
    type Input = u8;
    type State = u8;
    type Address = SocketAddr;
}

fn test_addr(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

#[test]
fn player_registry_new_is_empty() {
    let registry = PlayerRegistry::<TestConfig>::new();
    assert_eq!(registry.num_players(), 0);
    assert_eq!(registry.num_spectators(), 0);
    assert!(
        registry.local_player_handles().is_empty(),
        "registry.local_player_handles() is expected to be empty"
    );
    assert!(
        registry.remote_player_handles().is_empty(),
        "registry.remote_player_handles() is expected to be empty"
    );
    assert!(
        registry.spectator_handles().is_empty(),
        "registry.spectator_handles() is expected to be empty"
    );
}

#[test]
fn player_registry_default_is_empty() {
    let registry = PlayerRegistry::<TestConfig>::default();
    assert_eq!(registry.num_players(), 0);
    assert_eq!(registry.num_spectators(), 0);
}

#[test]
fn player_registry_with_local_player() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(0);
    registry.handles.insert(handle, PlayerType::Local);

    assert_eq!(registry.num_players(), 1);
    assert_eq!(registry.num_spectators(), 0);
    assert_eq!(
        registry.local_player_handles(),
        HandleVec::from_iter([handle])
    );
    assert!(
        registry.remote_player_handles().is_empty(),
        "registry.remote_player_handles() is expected to be empty"
    );
    assert!(
        registry.spectator_handles().is_empty(),
        "registry.spectator_handles() is expected to be empty"
    );
}

#[test]
fn player_registry_with_remote_player() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(1);
    let addr = test_addr(8080);
    registry.handles.insert(handle, PlayerType::Remote(addr));

    assert_eq!(registry.num_players(), 1);
    assert_eq!(registry.num_spectators(), 0);
    assert!(
        registry.local_player_handles().is_empty(),
        "registry.local_player_handles() is expected to be empty"
    );
    assert_eq!(
        registry.remote_player_handles(),
        HandleVec::from_iter([handle])
    );
    assert!(
        registry.spectator_handles().is_empty(),
        "registry.spectator_handles() is expected to be empty"
    );
}

#[test]
fn player_registry_with_spectator() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(10);
    let addr = test_addr(9090);
    registry.handles.insert(handle, PlayerType::Spectator(addr));

    assert_eq!(registry.num_players(), 0);
    assert_eq!(registry.num_spectators(), 1);
    assert!(
        registry.local_player_handles().is_empty(),
        "registry.local_player_handles() is expected to be empty"
    );
    assert!(
        registry.remote_player_handles().is_empty(),
        "registry.remote_player_handles() is expected to be empty"
    );
    let spectators = registry.spectator_handles();
    assert_eq!(spectators, HandleVec::from_iter([handle]));
}

#[test]
fn player_registry_mixed_players() {
    let mut registry = PlayerRegistry::<TestConfig>::new();

    // Add local player
    let local_handle = PlayerHandle::new(0);
    registry.handles.insert(local_handle, PlayerType::Local);

    // Add remote player
    let remote_handle = PlayerHandle::new(1);
    let remote_addr = test_addr(8080);
    registry
        .handles
        .insert(remote_handle, PlayerType::Remote(remote_addr));

    // Add spectator
    let spec_handle = PlayerHandle::new(10);
    let spec_addr = test_addr(9090);
    registry
        .handles
        .insert(spec_handle, PlayerType::Spectator(spec_addr));

    assert_eq!(registry.num_players(), 2); // local + remote
    assert_eq!(registry.num_spectators(), 1);
    assert_eq!(
        registry.local_player_handles(),
        HandleVec::from_iter([local_handle])
    );
    assert_eq!(
        registry.remote_player_handles(),
        HandleVec::from_iter([remote_handle])
    );
}

#[test]
fn player_registry_handles_by_address_remote() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let addr = test_addr(8080);

    let handle1 = PlayerHandle::new(1);
    registry.handles.insert(handle1, PlayerType::Remote(addr));

    // Look up by address
    let found = registry.handles_by_address(&addr);
    assert_eq!(found.len(), 1);
    assert!(found.contains(&handle1));
}

#[test]
fn player_registry_handles_by_address_spectator() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let addr = test_addr(9090);

    let handle = PlayerHandle::new(10);
    registry.handles.insert(handle, PlayerType::Spectator(addr));

    let found = registry.handles_by_address(&addr);
    assert_eq!(found.len(), 1);
    assert!(found.contains(&handle));
}

#[test]
fn player_registry_handles_by_address_not_found() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let addr = test_addr(8080);
    let other_addr = test_addr(9999);

    let handle = PlayerHandle::new(1);
    registry.handles.insert(handle, PlayerType::Remote(addr));

    // Look up different address
    let found = registry.handles_by_address(&other_addr);
    assert!(found.is_empty(), "found is expected to be empty");
}

#[test]
fn player_registry_handles_by_address_excludes_local() {
    let mut registry = PlayerRegistry::<TestConfig>::new();

    let handle = PlayerHandle::new(0);
    registry.handles.insert(handle, PlayerType::Local);

    // Local players don't have addresses, so any address lookup returns empty
    let found = registry.handles_by_address(&test_addr(1234));
    assert!(found.is_empty(), "found is expected to be empty");
}

#[test]
fn player_registry_multiple_handles_same_address() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let addr = test_addr(8080);

    // Two players at the same address (e.g., couch co-op on remote machine)
    let handle1 = PlayerHandle::new(1);
    let handle2 = PlayerHandle::new(2);
    registry.handles.insert(handle1, PlayerType::Remote(addr));
    registry.handles.insert(handle2, PlayerType::Remote(addr));

    let found = registry.handles_by_address(&addr);
    assert_eq!(found.len(), 2);
    assert!(found.contains(&handle1));
    assert!(found.contains(&handle2));
}

#[test]
fn player_registry_debug_format() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let addr = test_addr(8080);

    registry
        .handles
        .insert(PlayerHandle::new(0), PlayerType::Local);
    registry
        .handles
        .insert(PlayerHandle::new(1), PlayerType::Remote(addr));

    let debug_str = format!("{:?}", registry);
    assert!(debug_str.contains("PlayerRegistry"));
    assert!(debug_str.contains("handles"));
    assert!(debug_str.contains("remotes"));
    assert!(debug_str.contains("spectators"));
}

// ==========================================
// New Helper Method Tests
// ==========================================

#[test]
fn is_local_player_returns_true_for_local() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(0);
    registry.handles.insert(handle, PlayerType::Local);

    assert!(registry.is_local_player(handle));
}

#[test]
fn is_local_player_returns_false_for_remote() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(0);
    registry
        .handles
        .insert(handle, PlayerType::Remote(test_addr(8080)));

    assert!(!registry.is_local_player(handle));
}

#[test]
fn is_local_player_returns_false_for_unknown() {
    let registry = PlayerRegistry::<TestConfig>::new();
    assert!(!registry.is_local_player(PlayerHandle::new(99)));
}

#[test]
fn is_remote_player_returns_true_for_remote() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(1);
    registry
        .handles
        .insert(handle, PlayerType::Remote(test_addr(8080)));

    assert!(registry.is_remote_player(handle));
}

#[test]
fn is_remote_player_returns_false_for_local() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(0);
    registry.handles.insert(handle, PlayerType::Local);

    assert!(!registry.is_remote_player(handle));
}

#[test]
fn is_remote_player_returns_false_for_spectator() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(10);
    registry
        .handles
        .insert(handle, PlayerType::Spectator(test_addr(9090)));

    assert!(!registry.is_remote_player(handle));
}

#[test]
fn is_spectator_handle_returns_true_for_spectator() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(10);
    registry
        .handles
        .insert(handle, PlayerType::Spectator(test_addr(9090)));

    assert!(registry.is_spectator_handle(handle));
}

#[test]
fn is_spectator_handle_returns_false_for_remote() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(1);
    registry
        .handles
        .insert(handle, PlayerType::Remote(test_addr(8080)));

    assert!(!registry.is_spectator_handle(handle));
}

#[test]
fn player_type_returns_correct_type() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let local_handle = PlayerHandle::new(0);
    let remote_handle = PlayerHandle::new(1);
    let spec_handle = PlayerHandle::new(10);
    let remote_addr = test_addr(8080);
    let spec_addr = test_addr(9090);

    registry.handles.insert(local_handle, PlayerType::Local);
    registry
        .handles
        .insert(remote_handle, PlayerType::Remote(remote_addr));
    registry
        .handles
        .insert(spec_handle, PlayerType::Spectator(spec_addr));

    assert_eq!(registry.player_type(local_handle), Some(PlayerType::Local));
    assert_eq!(
        registry.player_type(remote_handle),
        Some(PlayerType::Remote(remote_addr))
    );
    assert_eq!(
        registry.player_type(spec_handle),
        Some(PlayerType::Spectator(spec_addr))
    );
    assert_eq!(registry.player_type(PlayerHandle::new(99)), None);
}

#[test]
fn num_local_players_counts_correctly() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    assert_eq!(registry.num_local_players(), 0);

    registry
        .handles
        .insert(PlayerHandle::new(0), PlayerType::Local);
    assert_eq!(registry.num_local_players(), 1);

    registry
        .handles
        .insert(PlayerHandle::new(1), PlayerType::Local);
    assert_eq!(registry.num_local_players(), 2);

    // Remote doesn't count
    registry
        .handles
        .insert(PlayerHandle::new(2), PlayerType::Remote(test_addr(8080)));
    assert_eq!(registry.num_local_players(), 2);
}

#[test]
fn num_remote_players_counts_correctly() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    assert_eq!(registry.num_remote_players(), 0);

    registry
        .handles
        .insert(PlayerHandle::new(1), PlayerType::Remote(test_addr(8080)));
    assert_eq!(registry.num_remote_players(), 1);

    // Spectator doesn't count as remote
    registry.handles.insert(
        PlayerHandle::new(10),
        PlayerType::Spectator(test_addr(9090)),
    );
    assert_eq!(registry.num_remote_players(), 1);
}

#[test]
fn all_player_handles_returns_all() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let h0 = PlayerHandle::new(0);
    let h1 = PlayerHandle::new(1);
    let h10 = PlayerHandle::new(10);

    registry.handles.insert(h0, PlayerType::Local);
    registry
        .handles
        .insert(h1, PlayerType::Remote(test_addr(8080)));
    registry
        .handles
        .insert(h10, PlayerType::Spectator(test_addr(9090)));

    let all = registry.all_player_handles();
    assert_eq!(all.len(), 3);
    assert!(all.contains(&h0));
    assert!(all.contains(&h1));
    assert!(all.contains(&h10));
}

// ==========================================
// remote_player_handle_required tests
// ==========================================

#[test]
fn remote_player_handle_required_returns_handle_for_single_remote() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    let handle = PlayerHandle::new(1);
    registry
        .handles
        .insert(handle, PlayerType::Remote(test_addr(8080)));

    let result = registry.remote_player_handle_required();
    assert!(result.is_ok());
    assert_eq!(result.unwrap(), handle);
}

#[test]
fn remote_player_handle_required_returns_error_for_no_remotes() {
    let registry = PlayerRegistry::<TestConfig>::new();

    let result = registry.remote_player_handle_required();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(
        matches!(
            err,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::NoRemotePlayers
            }
        ),
        "Expected NoRemotePlayers error, got: {:?}",
        err
    );
}

#[test]
fn remote_player_handle_required_returns_error_for_multiple_remotes() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    registry
        .handles
        .insert(PlayerHandle::new(0), PlayerType::Remote(test_addr(8080)));
    registry
        .handles
        .insert(PlayerHandle::new(1), PlayerType::Remote(test_addr(8081)));

    let result = registry.remote_player_handle_required();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(
        matches!(
            err,
            FortressError::InvalidRequestStructured {
                kind: InvalidRequestKind::MultipleRemotePlayers { count: 2 }
            }
        ),
        "Expected MultipleRemotePlayers error with count 2, got: {:?}",
        err
    );
}

#[test]
fn remote_player_handle_required_ignores_local_and_spectators() {
    let mut registry = PlayerRegistry::<TestConfig>::new();
    // Add a local player and a spectator - these shouldn't count
    registry
        .handles
        .insert(PlayerHandle::new(0), PlayerType::Local);
    registry.handles.insert(
        PlayerHandle::new(10),
        PlayerType::Spectator(test_addr(9090)),
    );

    // No remote players, so should return error
    let result = registry.remote_player_handle_required();
    assert!(result.is_err());
}
