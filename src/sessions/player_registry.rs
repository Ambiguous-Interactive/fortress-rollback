//! Player registry for tracking players and their connection states.
//!
//! This module provides the [`PlayerRegistry`] struct that manages all players
//! (local, remote, and spectators) and their protocol handlers.

use crate::error::{FortressError, InvalidRequestKind};
use crate::network::protocol::UdpProtocol;
use crate::{Config, HandleVec, PlayerHandle, PlayerType};
use std::collections::BTreeMap;

/// Registry tracking all players and their connection states.
///
/// # Note
///
/// This type is re-exported in [`__internal`](crate::__internal) for testing and fuzzing.
/// It is not part of the stable public API.
pub struct PlayerRegistry<T>
where
    T: Config,
{
    /// Map from player handles to their types.
    pub handles: BTreeMap<PlayerHandle, PlayerType<T::Address>>,
    /// Map from addresses to protocol handlers for remote players.
    pub remotes: BTreeMap<T::Address, UdpProtocol<T>>,
    /// Map from addresses to protocol handlers for spectators.
    pub spectators: BTreeMap<T::Address, UdpProtocol<T>>,
}

impl<T> std::fmt::Debug for PlayerRegistry<T>
where
    T: Config,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            handles,
            remotes,
            spectators,
        } = self;

        f.debug_struct("PlayerRegistry")
            .field("handles", handles)
            .field("remotes", &remotes.keys())
            .field("spectators", &spectators.keys())
            .finish()
    }
}

impl<T: Config> PlayerRegistry<T> {
    /// Creates a new empty player registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            handles: BTreeMap::new(),
            remotes: BTreeMap::new(),
            spectators: BTreeMap::new(),
        }
    }

    /// Returns an iterator over local player handles.
    ///
    /// This is a zero-allocation alternative to [`local_player_handles`].
    /// Use this when you only need to iterate once or want to avoid allocation.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::SocketAddr;
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// registry.handles.insert(PlayerHandle::new(0), PlayerType::Local);
    ///
    /// for handle in registry.local_player_handles_iter() {
    ///     assert_eq!(handle, PlayerHandle::new(0));
    /// }
    /// ```
    ///
    /// [`local_player_handles`]: Self::local_player_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn local_player_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> + '_ {
        self.handles
            .iter()
            .filter_map(|(k, v)| matches!(v, PlayerType::Local).then_some(*k))
    }

    /// Returns handles for all local players.
    ///
    /// For a zero-allocation alternative, see [`local_player_handles_iter`].
    ///
    /// [`local_player_handles_iter`]: Self::local_player_handles_iter
    #[must_use]
    pub fn local_player_handles(&self) -> HandleVec {
        self.local_player_handles_iter().collect()
    }

    /// Returns the single local player's handle, or an error if there isn't exactly one.
    ///
    /// This is a zero-allocation convenience method for the common case of games with exactly one
    /// local player (typical client in a networked game). It uses an iterator internally to avoid
    /// heap allocation. It returns an error if:
    /// - No local players are registered (`NoLocalPlayers`)
    /// - More than one local player is registered (`MultipleLocalPlayers`)
    ///
    /// For games with multiple local players (e.g., local co-op), use
    /// [`Self::local_player_handles`] instead.
    ///
    /// # Errors
    ///
    /// - [`InvalidRequestKind::NoLocalPlayers`] if no local players are registered.
    /// - [`InvalidRequestKind::MultipleLocalPlayers`] if more than one local player is registered.
    ///
    /// [`InvalidRequestKind::NoLocalPlayers`]: crate::InvalidRequestKind::NoLocalPlayers
    /// [`InvalidRequestKind::MultipleLocalPlayers`]: crate::InvalidRequestKind::MultipleLocalPlayers
    #[must_use = "returns the local player handle which should be used"]
    pub fn local_player_handle_required(&self) -> Result<PlayerHandle, FortressError> {
        let mut iter = self.local_player_handles_iter();
        match (iter.next(), iter.next()) {
            (None, _) => Err(InvalidRequestKind::NoLocalPlayers.into()),
            (Some(handle), None) => Ok(handle),
            (Some(_), Some(_)) => {
                let count = 2_usize.saturating_add(iter.count());
                Err(InvalidRequestKind::MultipleLocalPlayers { count }.into())
            },
        }
    }

    /// Returns an iterator over remote player handles.
    ///
    /// This is a zero-allocation alternative to [`remote_player_handles`].
    /// Use this when you only need to iterate once or want to avoid allocation.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
    /// registry.handles.insert(PlayerHandle::new(1), PlayerType::Remote(addr));
    ///
    /// for handle in registry.remote_player_handles_iter() {
    ///     assert_eq!(handle, PlayerHandle::new(1));
    /// }
    /// ```
    ///
    /// [`remote_player_handles`]: Self::remote_player_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn remote_player_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> + '_ {
        self.handles
            .iter()
            .filter_map(|(k, v)| matches!(v, PlayerType::Remote(_)).then_some(*k))
    }

    /// Returns handles for all remote players.
    ///
    /// For a zero-allocation alternative, see [`remote_player_handles_iter`].
    ///
    /// [`remote_player_handles_iter`]: Self::remote_player_handles_iter
    #[must_use]
    pub fn remote_player_handles(&self) -> HandleVec {
        self.remote_player_handles_iter().collect()
    }

    /// Returns the single remote player's handle, or an error if there isn't exactly one.
    ///
    /// This is a zero-allocation convenience method for the common case of 1v1 games
    /// with exactly one remote player. It uses an iterator internally to avoid heap
    /// allocation. It returns an error if:
    /// - No remote players are registered (`NoRemotePlayers`)
    /// - More than one remote player is registered (`MultipleRemotePlayers`)
    ///
    /// For games with multiple remote players, use [`Self::remote_player_handles`] instead.
    ///
    /// # Errors
    ///
    /// - [`InvalidRequestKind::NoRemotePlayers`] if no remote players are registered.
    /// - [`InvalidRequestKind::MultipleRemotePlayers`] if more than one remote player is registered.
    ///
    /// [`InvalidRequestKind::NoRemotePlayers`]: crate::InvalidRequestKind::NoRemotePlayers
    /// [`InvalidRequestKind::MultipleRemotePlayers`]: crate::InvalidRequestKind::MultipleRemotePlayers
    #[must_use = "returns the remote player handle which should be used"]
    pub fn remote_player_handle_required(&self) -> Result<PlayerHandle, FortressError> {
        let mut iter = self.remote_player_handles_iter();
        match (iter.next(), iter.next()) {
            (None, _) => Err(InvalidRequestKind::NoRemotePlayers.into()),
            (Some(handle), None) => Ok(handle),
            (Some(_), Some(_)) => {
                let count = 2_usize.saturating_add(iter.count());
                Err(InvalidRequestKind::MultipleRemotePlayers { count }.into())
            },
        }
    }

    /// Returns an iterator over spectator handles.
    ///
    /// This is a zero-allocation alternative to [`spectator_handles`].
    /// Use this when you only need to iterate once or want to avoid allocation.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9090);
    /// registry.handles.insert(PlayerHandle::new(10), PlayerType::Spectator(addr));
    ///
    /// for handle in registry.spectator_handles_iter() {
    ///     assert_eq!(handle, PlayerHandle::new(10));
    /// }
    /// ```
    ///
    /// [`spectator_handles`]: Self::spectator_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn spectator_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> + '_ {
        self.handles
            .iter()
            .filter_map(|(k, v)| matches!(v, PlayerType::Spectator(_)).then_some(*k))
    }

    /// Returns handles for all spectators.
    ///
    /// For a zero-allocation alternative, see [`spectator_handles_iter`].
    ///
    /// [`spectator_handles_iter`]: Self::spectator_handles_iter
    #[must_use]
    pub fn spectator_handles(&self) -> HandleVec {
        self.spectator_handles_iter().collect()
    }

    /// Returns the number of players (local + remote, excluding spectators).
    #[must_use]
    pub fn num_players(&self) -> usize {
        self.handles
            .values()
            .filter(|v| matches!(v, PlayerType::Local | PlayerType::Remote(_)))
            .count()
    }

    /// Returns the number of spectators.
    #[must_use]
    pub fn num_spectators(&self) -> usize {
        self.spectator_handles_iter().count()
    }

    /// Returns an iterator over handles associated with a given address.
    ///
    /// This is a zero-allocation alternative to [`handles_by_address`].
    /// Use this when you only need to iterate once or want to avoid allocation.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
    /// registry.handles.insert(PlayerHandle::new(1), PlayerType::Remote(addr));
    ///
    /// for handle in registry.handles_by_address_iter(&addr) {
    ///     assert_eq!(handle, PlayerHandle::new(1));
    /// }
    /// ```
    ///
    /// [`handles_by_address`]: Self::handles_by_address
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn handles_by_address_iter<'a>(
        &'a self,
        addr: &'a T::Address,
    ) -> impl Iterator<Item = PlayerHandle> + 'a {
        self.handles
            .iter()
            .filter_map(move |(h, player_type)| match player_type {
                PlayerType::Local => None,
                PlayerType::Remote(a) | PlayerType::Spectator(a) => (a == addr).then_some(*h),
            })
    }

    /// Returns all handles associated with a given address.
    ///
    /// For a zero-allocation alternative, see [`handles_by_address_iter`].
    ///
    /// [`handles_by_address_iter`]: Self::handles_by_address_iter
    #[must_use]
    pub fn handles_by_address(&self, addr: &T::Address) -> HandleVec {
        self.handles_by_address_iter(addr).collect()
    }

    /// Returns `true` if the given handle refers to a local player.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::SocketAddr;
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// let handle = PlayerHandle::new(0);
    /// registry.handles.insert(handle, PlayerType::Local);
    ///
    /// assert!(registry.is_local_player(handle));
    /// assert!(!registry.is_local_player(PlayerHandle::new(1)));
    /// ```
    #[must_use]
    pub fn is_local_player(&self, handle: PlayerHandle) -> bool {
        matches!(self.handles.get(&handle), Some(PlayerType::Local))
    }

    /// Returns `true` if the given handle refers to a remote player.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// let handle = PlayerHandle::new(0);
    /// let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
    /// registry.handles.insert(handle, PlayerType::Remote(addr));
    ///
    /// assert!(registry.is_remote_player(handle));
    /// assert!(!registry.is_remote_player(PlayerHandle::new(1)));
    /// ```
    #[must_use]
    pub fn is_remote_player(&self, handle: PlayerHandle) -> bool {
        matches!(self.handles.get(&handle), Some(PlayerType::Remote(_)))
    }

    /// Returns `true` if the given handle refers to a spectator.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// let handle = PlayerHandle::new(10);
    /// let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9090);
    /// registry.handles.insert(handle, PlayerType::Spectator(addr));
    ///
    /// assert!(registry.is_spectator_handle(handle));
    /// assert!(!registry.is_spectator_handle(PlayerHandle::new(0)));
    /// ```
    #[must_use]
    pub fn is_spectator_handle(&self, handle: PlayerHandle) -> bool {
        matches!(self.handles.get(&handle), Some(PlayerType::Spectator(_)))
    }

    /// Returns the player type for the given handle, if registered.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// let handle = PlayerHandle::new(0);
    /// registry.handles.insert(handle, PlayerType::Local);
    ///
    /// assert_eq!(registry.player_type(handle), Some(PlayerType::Local));
    /// assert_eq!(registry.player_type(PlayerHandle::new(99)), None);
    /// ```
    #[must_use]
    pub fn player_type(&self, handle: PlayerHandle) -> Option<PlayerType<T::Address>> {
        self.handles.get(&handle).cloned()
    }

    /// Returns the number of local players.
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::SocketAddr;
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// assert_eq!(registry.num_local_players(), 0);
    ///
    /// registry.handles.insert(PlayerHandle::new(0), PlayerType::Local);
    /// assert_eq!(registry.num_local_players(), 1);
    /// ```
    #[must_use]
    pub fn num_local_players(&self) -> usize {
        self.local_player_handles_iter().count()
    }

    /// Returns the number of remote players (excluding spectators).
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
    /// registry.handles.insert(PlayerHandle::new(1), PlayerType::Remote(addr));
    ///
    /// assert_eq!(registry.num_remote_players(), 1);
    /// ```
    #[must_use]
    pub fn num_remote_players(&self) -> usize {
        self.remote_player_handles_iter().count()
    }

    /// Returns an iterator over all registered player handles.
    ///
    /// This is a zero-allocation alternative to [`all_player_handles`].
    /// Handles are returned in sorted order (BTreeMap iteration order).
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// registry.handles.insert(PlayerHandle::new(0), PlayerType::Local);
    /// let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
    /// registry.handles.insert(PlayerHandle::new(1), PlayerType::Remote(addr));
    ///
    /// let count = registry.all_player_handles_iter().count();
    /// assert_eq!(count, 2);
    /// ```
    ///
    /// [`all_player_handles`]: Self::all_player_handles
    #[must_use = "iterators are lazy and do nothing unless consumed"]
    pub fn all_player_handles_iter(&self) -> impl Iterator<Item = PlayerHandle> + '_ {
        self.handles.keys().copied()
    }

    /// Returns all registered player handles in sorted order.
    ///
    /// This includes local players, remote players, and spectators.
    /// For a zero-allocation alternative, see [`all_player_handles_iter`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use fortress_rollback::sessions::player_registry::PlayerRegistry;
    /// # use fortress_rollback::{PlayerHandle, PlayerType};
    /// # use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    /// # struct TestConfig;
    /// # impl fortress_rollback::Config for TestConfig {
    /// #     type Input = u8;
    /// #     type State = u8;
    /// #     type Address = SocketAddr;
    /// # }
    /// let mut registry = PlayerRegistry::<TestConfig>::new();
    /// registry.handles.insert(PlayerHandle::new(0), PlayerType::Local);
    /// let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
    /// registry.handles.insert(PlayerHandle::new(1), PlayerType::Remote(addr));
    ///
    /// let handles = registry.all_player_handles();
    /// assert_eq!(handles.len(), 2);
    /// ```
    ///
    /// [`all_player_handles_iter`]: Self::all_player_handles_iter
    #[must_use]
    pub fn all_player_handles(&self) -> HandleVec {
        self.all_player_handles_iter().collect()
    }
}

impl<T: Config> Default for PlayerRegistry<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;
