//! Player-handle queries and address lookup for [`P2PSession`].
//!
//! Extracted from `p2p_session.rs` as a behavior-preserving module split
//! (#593/#830). This module owns the local/remote/spectator classification and
//! the handle iteration surfaces. It is an inherent-method module, so the
//! public API does not change.
//!
//! Kept as a direct child of `p2p_session` so the moved public methods keep
//! their exact module path and signatures in the API snapshot.

use super::*;

impl<T: Config> P2PSession<T> {
    /// Returns the handles of local players that have been added.
    #[must_use]
    pub fn local_player_handles(&self) -> HandleVec {
        self.player_reg.local_player_handles()
    }

    /// Returns the handle for the first local player, if any.
    ///
    /// This is a zero-allocation convenience method for games with a single local player.
    /// For games with multiple local players, use [`Self::local_player_handles`].
    ///
    /// # Returns
    ///
    /// The first local player's handle, or `None` if there are no local players.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// // Typical usage: get the local player's handle for input submission
    /// if let Some(handle) = session.local_player_handle() {
    ///     session.add_local_input(handle, local_input)?;
    /// }
    /// ```
    #[must_use]
    pub fn local_player_handle(&self) -> Option<PlayerHandle> {
        self.player_reg.local_player_handles_iter().next()
    }

    /// Returns the single local player's handle, or an error if there isn't exactly one.
    ///
    /// This is a zero-allocation convenience method for the common case of games with exactly one
    /// local player (typical client in a networked game). It returns an error if:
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
    /// # Examples
    ///
    /// ```ignore
    /// // Typical usage for single-local-player games
    /// let handle = session.local_player_handle_required()?;
    /// session.add_local_input(handle, local_input)?;
    /// ```
    ///
    /// [`InvalidRequestKind::NoLocalPlayers`]: crate::InvalidRequestKind::NoLocalPlayers
    /// [`InvalidRequestKind::MultipleLocalPlayers`]: crate::InvalidRequestKind::MultipleLocalPlayers
    #[must_use = "returns the local player handle which should be used"]
    pub fn local_player_handle_required(&self) -> Result<PlayerHandle, FortressError> {
        self.player_reg.local_player_handle_required()
    }

    /// Returns the first remote player's handle, if any.
    ///
    /// This is a zero-allocation convenience method for games with a single remote player
    /// (typical 1v1 networked game). For games with multiple remote players,
    /// use [`Self::remote_player_handles`].
    ///
    /// # Examples
    ///
    /// ```ignore
    /// if let Some(remote) = session.remote_player_handle() {
    ///     println!("Connected to remote player: {:?}", remote);
    /// }
    /// ```
    #[must_use]
    pub fn remote_player_handle(&self) -> Option<PlayerHandle> {
        self.player_reg.remote_player_handles_iter().next()
    }

    /// Returns the single remote player's handle, or an error if there isn't exactly one.
    ///
    /// This is the preferred zero-allocation method for 1v1 games where you expect exactly one
    /// remote opponent. For games with multiple remote players, use [`Self::remote_player_handles`] instead.
    ///
    /// # Errors
    ///
    /// * [`FortressError::InvalidRequestStructured`] with [`InvalidRequestKind::NoRemotePlayers`]
    ///   if no remote players are registered.
    /// * [`FortressError::InvalidRequestStructured`] with [`InvalidRequestKind::MultipleRemotePlayers`]
    ///   if more than one remote player is registered.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// // Typical 1v1 game: get the opponent's handle
    /// let opponent = session.remote_player_handle_required()?;
    /// let stats = session.network_stats(opponent)?;
    /// println!("Ping to opponent: {}ms", stats.ping);
    /// ```
    ///
    /// [`FortressError::InvalidRequestStructured`]: crate::FortressError::InvalidRequestStructured
    /// [`InvalidRequestKind::NoRemotePlayers`]: crate::InvalidRequestKind::NoRemotePlayers
    /// [`InvalidRequestKind::MultipleRemotePlayers`]: crate::InvalidRequestKind::MultipleRemotePlayers
    #[must_use = "returns the remote player handle which should be used"]
    pub fn remote_player_handle_required(&self) -> Result<PlayerHandle, FortressError> {
        self.player_reg.remote_player_handle_required()
    }

    /// Returns `true` if the given handle refers to a local player.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.all_player_handles() {
    ///     if session.is_local_player(handle) {
    ///         session.add_local_input(handle, get_local_input())?;
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn is_local_player(&self, handle: PlayerHandle) -> bool {
        self.player_reg.is_local_player(handle)
    }

    /// Returns `true` if the given handle refers to a remote player.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.all_player_handles() {
    ///     if session.is_remote_player(handle) {
    ///         println!("Remote player: {:?}", handle);
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn is_remote_player(&self, handle: PlayerHandle) -> bool {
        self.player_reg.is_remote_player(handle)
    }

    /// Returns `true` if the given handle refers to a spectator.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.spectator_handles() {
    ///     assert!(session.is_spectator_handle(handle));
    /// }
    /// ```
    #[must_use]
    pub fn is_spectator_handle(&self, handle: PlayerHandle) -> bool {
        self.player_reg.is_spectator_handle(handle)
    }

    /// Returns the player type for the given handle, if registered.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// match session.player_type(handle) {
    ///     Some(PlayerType::Local) => println!("Local player"),
    ///     Some(PlayerType::Remote(addr)) => println!("Remote at {}", addr),
    ///     Some(PlayerType::Spectator(addr)) => println!("Spectator at {}", addr),
    ///     None => println!("Unknown handle"),
    /// }
    /// ```
    #[must_use]
    pub fn player_type(&self, handle: PlayerHandle) -> Option<PlayerType<T::Address>> {
        self.player_reg.player_type(handle)
    }

    /// Returns the number of local players in the session.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// if session.num_local_players() > 1 {
    ///     println!("This is a local co-op session");
    /// }
    /// ```
    #[must_use]
    pub fn num_local_players(&self) -> usize {
        self.player_reg.num_local_players()
    }

    /// Returns the number of remote players in the session (excluding spectators).
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let remote_count = session.num_remote_players();
    /// println!("Connected to {} remote players", remote_count);
    /// ```
    #[must_use]
    pub fn num_remote_players(&self) -> usize {
        self.player_reg.num_remote_players()
    }

    /// Returns all registered player handles in sorted order.
    ///
    /// This includes local players, remote players, and spectators.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// for handle in session.all_player_handles() {
    ///     println!("Player handle: {:?}", handle);
    /// }
    /// ```
    #[must_use]
    pub fn all_player_handles(&self) -> HandleVec {
        self.player_reg.all_player_handles()
    }

    /// Returns the handles of remote players that have been added.
    #[must_use]
    pub fn remote_player_handles(&self) -> HandleVec {
        self.player_reg.remote_player_handles()
    }

    /// Returns the handles of spectators that have been added.
    #[must_use]
    pub fn spectator_handles(&self) -> HandleVec {
        self.player_reg.spectator_handles()
    }

    /// Returns all handles associated to a certain address.
    #[must_use]
    pub fn handles_by_address(&self, addr: &T::Address) -> HandleVec {
        self.player_reg.handles_by_address(addr)
    }
}
