//! Structured telemetry pipeline for specification violations.
//!
//! This module provides an observable system for tracking specification violations
//! and internal invariant failures. Instead of just logging with `tracing::warn!`,
//! violations are structured data that can be:
//!
//! - Logged via tracing (default behavior, backward compatible)
//! - Collected programmatically for testing
//! - Sent to custom observers (metrics, alerting, etc.)
//!
//! # Example
//!
//! ```
//! use fortress_rollback::telemetry::{ViolationSeverity, ViolationKind, CollectingObserver};
//! use std::sync::Arc;
//!
//! // Create a collecting observer for tests
//! let observer = Arc::new(CollectingObserver::new());
//!
//! // Check violations after some operations
//! assert!(observer.violations().is_empty(), "unexpected violations");
//! ```

use crate::network::network_stats::NetworkStats;
use crate::sync::Mutex;
#[cfg(feature = "json")]
use crate::{
    json::{serialize_json, JsonStyle},
    JsonSerializationError,
};
use crate::{Frame, PlayerHandle};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

/// Exact violation-site exercise hook for the nightly census.
///
/// Enabled only by the `violation-census` feature outside Loom builds. When
/// `FORTRESS_VIOLATION_CENSUS_DIR` names a directory, each newly observed
/// reporting location is written to a bounded per-process artifact. The hook is
/// strictly diagnostic: filesystem failures never affect gameplay, and normal
/// builds compile it out entirely.
#[cfg(all(feature = "violation-census", not(loom)))]
mod violation_census {
    use crate::sync::Mutex;
    use std::collections::BTreeSet;
    use std::fmt::Write as _;
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::OnceLock;

    /// Per-process cap; must not exceed the nightly census parser's
    /// per-artifact limit.
    const MAX_LOCATIONS: usize = 256;
    /// Complete artifact budget; keeps escaped output below the parser's
    /// per-artifact byte limit even when every character is escaped.
    const MAX_ARTIFACT_BYTES: usize = 32 * 1024;
    /// Fixed headroom for the closing `]...}` and truncation flag.
    const FOOTER_BYTES: usize = 32;
    /// Run identifiers longer than this are ignored rather than widening the
    /// artifact header past its budget.
    const MAX_RUN_ID_BYTES: usize = 128;
    static OBSERVED: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    static TRUNCATED: AtomicBool = AtomicBool::new(false);
    static TRUNCATION_RECORDED: AtomicBool = AtomicBool::new(false);
    static DIRECTORY: OnceLock<Option<PathBuf>> = OnceLock::new();
    static RUN_ID: OnceLock<Option<String>> = OnceLock::new();

    /// Records one reporting location, if the census is enabled.
    #[cold]
    #[inline(never)]
    pub(super) fn record(location: &'static str) {
        let Some(directory) = directory() else {
            return;
        };
        let mut observed = OBSERVED.lock();
        if observed.contains(location) {
            return;
        }
        if observed.len() >= MAX_LOCATIONS {
            TRUNCATED.store(true, Ordering::Relaxed);
            if !TRUNCATION_RECORDED.load(Ordering::Relaxed) {
                record_truncation(directory, &observed);
            }
            return;
        }
        observed.insert(location);
        // Diagnostic only: an unwritable census directory must not change
        // violation handling. Undo the insertion so a later report retries.
        if write_snapshot(
            directory,
            &observed,
            TRUNCATED.load(Ordering::Relaxed),
            run_id(),
        )
        .is_err()
        {
            observed.remove(location);
        } else if TRUNCATED.load(Ordering::Relaxed) {
            TRUNCATION_RECORDED.store(true, Ordering::Relaxed);
        }
    }

    fn record_truncation(directory: &Path, observed: &BTreeSet<&'static str>) {
        if write_snapshot(directory, observed, true, run_id()).is_ok() {
            TRUNCATION_RECORDED.store(true, Ordering::Relaxed);
        }
    }

    fn directory() -> Option<&'static Path> {
        DIRECTORY
            .get_or_init(|| {
                std::env::var_os("FORTRESS_VIOLATION_CENSUS_DIR")
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
            })
            .as_deref()
    }

    fn run_id() -> Option<&'static str> {
        RUN_ID
            .get_or_init(|| {
                std::env::var("FORTRESS_VIOLATION_CENSUS_RUN_ID")
                    .ok()
                    .filter(|value| !value.is_empty() && value.len() <= MAX_RUN_ID_BYTES)
            })
            .as_deref()
    }

    /// Writes a bounded snapshot of the observed set for this process,
    /// replacing any earlier snapshot. The artifact records the `truncated`
    /// flag when the count or byte budget dropped part of the set; only I/O
    /// errors are returned.
    pub(super) fn write_snapshot(
        directory: &Path,
        observed: &BTreeSet<&'static str>,
        truncated: bool,
        run_id: Option<&str>,
    ) -> std::io::Result<()> {
        let name = format!("observations-{}.json", std::process::id());
        let target = directory.join(&name);
        let temporary = directory.join(format!("{name}.tmp"));
        // alloc-bound: capped at MAX_ARTIFACT_BYTES (32 KiB) plus footer headroom.
        let mut artifact = String::with_capacity(MAX_ARTIFACT_BYTES);
        artifact.push_str("{\"schema_version\":1,\"run_id\":");
        match run_id {
            None => artifact.push_str("null"),
            Some(run_id) => {
                artifact.push('"');
                push_json_escaped(&mut artifact, run_id);
                artifact.push('"');
            },
        }
        artifact.push_str(",\"process_id\":");
        artifact.push_str(&std::process::id().to_string());
        artifact.push_str(",\"locations\":[");
        let mut wrote_any = false;
        let mut omitted = false;
        // alloc-bound: the loop stops once MAX_ARTIFACT_BYTES is reached.
        for location in observed {
            let needed = json_escaped_len(location).saturating_add(4);
            if artifact.len() + needed + FOOTER_BYTES > MAX_ARTIFACT_BYTES {
                omitted = true;
                break;
            }
            if wrote_any {
                artifact.push(',');
            }
            artifact.push('"');
            push_json_escaped(&mut artifact, location);
            artifact.push('"');
            wrote_any = true;
        }
        artifact.push_str("],\"truncated\":");
        artifact.push_str(if truncated || omitted {
            "true"
        } else {
            "false"
        });
        artifact.push_str("}\n");
        {
            let mut file = fs::File::create(&temporary)?;
            file.write_all(artifact.as_bytes())?;
        }
        fs::rename(&temporary, &target)
    }

    fn json_escaped_len(value: &str) -> usize {
        value
            .chars()
            .map(|character| match character {
                '"' | '\\' | '\n' | '\r' | '\t' => 2,
                control if control < '\u{20}' => 6,
                other => other.len_utf8(),
            })
            .sum()
    }

    fn push_json_escaped(output: &mut String, value: &str) {
        for character in value.chars() {
            match character {
                '"' => output.push_str("\\\""),
                '\\' => output.push_str("\\\\"),
                '\n' => output.push_str("\\n"),
                '\r' => output.push_str("\\r"),
                '\t' => output.push_str("\\t"),
                control if control < '\u{20}' => {
                    let _ = write!(output, "\\u{:04x}", u32::from(control));
                },
                other => output.push(other),
            }
        }
    }
}

/// Custom serializer for `Option<Frame>` that outputs clean integers or null.
///
/// - `None` → `null`
/// - `Some(Frame::NULL)` → `null`
/// - `Some(Frame(n))` where n >= 0 → `n`
mod frame_serializer {
    use crate::Frame;
    use serde::Serializer;

    #[allow(clippy::ref_option)]
    pub fn serialize<S>(frame: &Option<Frame>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match frame {
            None => serializer.serialize_none(),
            Some(f) if f.is_null() => serializer.serialize_none(),
            Some(f) => serializer.serialize_i32(f.as_i32()),
        }
    }
}

/// Severity of a specification violation.
///
/// Severities are ordered from least to most severe, allowing filtering
/// and comparison operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationSeverity {
    /// Unexpected but recoverable - operation continued with fallback.
    ///
    /// Example: A minor timing issue that was automatically corrected.
    Warning,
    /// Serious issue - operation may have degraded behavior.
    ///
    /// Example: Frame mismatch after load that may affect simulation.
    Error,
    /// Critical invariant broken - state may be corrupted.
    ///
    /// Example: Input queue corruption that could cause desync.
    Critical,
}

impl ViolationSeverity {
    /// Returns a string representation suitable for logging/metrics labels.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Critical => "critical",
        }
    }
}

impl std::fmt::Display for ViolationSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Categories of specification violations.
///
/// Each category corresponds to a major subsystem of the library,
/// making it easy to filter and route violations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationKind {
    /// Frame synchronization invariant violated.
    ///
    /// Examples:
    /// - Frame counter mismatch after load
    /// - Unexpected frame value during resimulation
    FrameSync,
    /// Input queue invariant violated.
    ///
    /// Examples:
    /// - Gap in input sequence
    /// - Confirmation of already-confirmed input
    InputQueue,
    /// State save/load invariant violated.
    ///
    /// Examples:
    /// - Loading non-existent state
    /// - State checksum mismatch
    StateManagement,
    /// Network protocol invariant violated.
    ///
    /// Examples:
    /// - Unexpected message type
    /// - Protocol state machine error
    NetworkProtocol,
    /// Checksum or desync detection issue.
    ///
    /// Examples:
    /// - Local/remote checksum mismatch
    /// - Unable to compute checksum
    ChecksumMismatch,
    /// Configuration constraint violated.
    ///
    /// Examples:
    /// - Invalid parameter combination
    /// - Constraint violation at runtime
    Configuration,
    /// Internal logic error (should never happen).
    ///
    /// These violations indicate bugs in the library itself.
    InternalError,
    /// Runtime invariant check failed.
    ///
    /// These violations indicate that a type's invariants were broken,
    /// which could lead to undefined behavior or incorrect results.
    /// Only checked in debug builds or when `paranoid` feature is enabled.
    Invariant,
    /// Synchronization protocol issues.
    ///
    /// Examples:
    /// - Excessive sync retries due to packet loss
    /// - Sync duration exceeding expected time
    /// - Repeated sync failures before connection established
    Synchronization,
    /// Arithmetic overflow detected.
    ///
    /// This indicates that a frame counter or similar value would overflow.
    /// In practice, this should never happen (at 60 FPS, i32::MAX takes ~1.14 years),
    /// but detecting it helps catch bugs in edge cases or adversarial inputs.
    ArithmeticOverflow,
}

impl ViolationKind {
    /// Returns a string representation suitable for logging/metrics labels.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::FrameSync => "frame_sync",
            Self::InputQueue => "input_queue",
            Self::StateManagement => "state_management",
            Self::NetworkProtocol => "network_protocol",
            Self::ChecksumMismatch => "checksum_mismatch",
            Self::Configuration => "configuration",
            Self::InternalError => "internal_error",
            Self::Invariant => "invariant",
            Self::Synchronization => "synchronization",
            Self::ArithmeticOverflow => "arithmetic_overflow",
        }
    }
}

impl std::fmt::Display for ViolationKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A recorded specification violation.
///
/// Contains all relevant context for diagnosing and responding to
/// a violation of expected behavior or invariants.
///
/// # Serialization
///
/// This type implements `serde::Serialize` for structured JSON output.
/// The frame field is serialized as `null` for [`Frame::NULL`], or as an
/// integer for valid frames.
///
/// # Example
///
/// ```
/// use fortress_rollback::telemetry::{SpecViolation, ViolationSeverity, ViolationKind};
/// use fortress_rollback::Frame;
///
/// let violation = SpecViolation::new(
///     ViolationSeverity::Warning,
///     ViolationKind::FrameSync,
///     "frame mismatch",
///     "sync.rs:42",
/// ).with_frame(Frame::new(100))
///  .with_context("expected", "50")
///  .with_context("actual", "100");
///
/// // Serialize to JSON
/// let json = serde_json::to_string(&violation)?;
/// assert!(json.contains(r#""severity":"warning""#));
/// assert!(json.contains(r#""kind":"frame_sync""#));
/// assert!(json.contains(r#""frame":100"#));
/// # Ok::<(), serde_json::Error>(())
/// ```
#[derive(Debug, Clone, serde::Serialize)]
pub struct SpecViolation {
    /// The severity level of this violation.
    pub severity: ViolationSeverity,
    /// The category/subsystem where the violation occurred.
    pub kind: ViolationKind,
    /// Human-readable description of what went wrong.
    pub message: String,
    /// Source location where the violation was detected (file:line).
    pub location: &'static str,
    /// The game frame at which the violation occurred, if applicable.
    ///
    /// Serialized as an integer for valid frames, or `null` for `None`/[`Frame::NULL`].
    #[serde(serialize_with = "frame_serializer::serialize")]
    pub frame: Option<Frame>,
    /// Additional structured context as key-value pairs.
    ///
    /// This can include values like player handles, expected vs actual
    /// values, or other diagnostic information.
    pub context: BTreeMap<String, String>,
}

impl SpecViolation {
    /// Creates a new specification violation.
    ///
    /// Marked `#[cold]` because violations should be rare in normal operation.
    /// `#[inline(never)]` prevents error-path code from polluting caller instruction cache.
    ///
    /// # Feature: `violation-census`
    ///
    /// With the `violation-census` feature (outside Loom builds), this
    /// constructor also offers `location` to the nightly exercise census when
    /// `FORTRESS_VIOLATION_CENSUS_DIR` is set. The write is diagnostic; any
    /// filesystem failure is ignored and never changes the returned violation.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn new(
        severity: ViolationSeverity,
        kind: ViolationKind,
        message: impl Into<String>,
        location: &'static str,
    ) -> Self {
        #[cfg(all(feature = "violation-census", not(loom)))]
        violation_census::record(location);
        Self {
            severity,
            kind,
            message: message.into(),
            location,
            frame: None,
            context: BTreeMap::new(),
        }
    }

    /// Sets the frame at which this violation occurred.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn with_frame(mut self, frame: Frame) -> Self {
        self.frame = Some(frame);
        self
    }

    /// Adds a context key-value pair.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn with_context(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.context.insert(key.into(), value.into());
        self
    }

    /// Serializes this violation to compact JSON while preserving errors.
    ///
    /// # Errors
    ///
    /// Returns [`JsonSerializationError`] if serialization fails or the exact
    /// output buffer cannot be reserved.
    ///
    /// # Example
    ///
    /// ```
    /// use fortress_rollback::telemetry::{SpecViolation, ViolationSeverity, ViolationKind};
    /// use fortress_rollback::Frame;
    ///
    /// let violation = SpecViolation::new(
    ///     ViolationSeverity::Warning,
    ///     ViolationKind::FrameSync,
    ///     "test",
    ///     "test.rs:1",
    /// ).with_frame(Frame::new(42));
    ///
    /// # #[cfg(feature = "json")]
    /// # {
    /// let json = violation.try_to_json()?;
    /// assert!(json.contains(r#""frame":42"#));
    /// # }
    /// # Ok::<(), fortress_rollback::JsonSerializationError>(())
    /// ```
    #[cfg(feature = "json")]
    pub fn try_to_json(&self) -> Result<String, JsonSerializationError> {
        serialize_json(self, JsonStyle::Compact)
    }

    /// Serializes this violation to a compact JSON string.
    ///
    /// This compatibility wrapper returns `None` for any error from
    /// [`try_to_json`](Self::try_to_json). Use the fallible method when the
    /// failure cause matters.
    #[cfg(feature = "json")]
    #[must_use]
    pub fn to_json(&self) -> Option<String> {
        self.try_to_json().ok()
    }

    /// Serializes this violation to pretty-printed JSON while preserving errors.
    ///
    /// # Errors
    ///
    /// Returns [`JsonSerializationError`] if serialization fails or the exact
    /// output buffer cannot be reserved.
    #[cfg(feature = "json")]
    pub fn try_to_json_pretty(&self) -> Result<String, JsonSerializationError> {
        serialize_json(self, JsonStyle::Pretty)
    }

    /// Serializes this violation to a pretty-printed JSON string.
    ///
    /// This compatibility wrapper returns `None` for any error from
    /// [`try_to_json_pretty`](Self::try_to_json_pretty).
    #[cfg(feature = "json")]
    #[must_use]
    pub fn to_json_pretty(&self) -> Option<String> {
        self.try_to_json_pretty().ok()
    }
}

impl std::fmt::Display for SpecViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}/{}] {} (at {}",
            self.severity, self.kind, self.message, self.location
        )?;
        if let Some(frame) = self.frame {
            write!(f, ", frame={frame}")?;
        }
        if !self.context.is_empty() {
            write!(f, ", context={:?}", self.context)?;
        }
        write!(f, ")")
    }
}

/// Trait for observing specification violations.
///
/// Implement this trait to create custom observers that can react to
/// violations in various ways (logging, metrics, alerting, etc.).
///
/// # Thread Safety
///
/// When the `sync-send` feature is enabled, observers must be `Send + Sync`
/// to allow sharing across threads.
///
/// # Example
///
/// ```
/// use fortress_rollback::telemetry::{ViolationObserver, SpecViolation};
///
/// struct MetricsObserver {
///     // Your metrics implementation
/// }
///
/// impl ViolationObserver for MetricsObserver {
///     fn on_violation(&self, violation: &SpecViolation) {
///         // Increment a counter, send to monitoring system, etc.
///         println!("Violation: {}", violation);
///     }
/// }
/// ```
#[cfg(feature = "sync-send")]
pub trait ViolationObserver: Send + Sync {
    /// Called when a specification violation is detected.
    ///
    /// This method should be relatively quick to execute, as it may be
    /// called during time-critical operations.
    fn on_violation(&self, violation: &SpecViolation);
}

#[cfg(not(feature = "sync-send"))]
/// Trait for observing specification violations.
///
/// Implement this trait to create custom observers that can react to
/// violations in various ways (logging, metrics, alerting, etc.).
pub trait ViolationObserver {
    /// Called when a specification violation is detected.
    fn on_violation(&self, violation: &SpecViolation);
}

/// Built-in observer that logs violations via the `tracing` crate.
///
/// This is the default observer that maintains backward compatibility
/// with the previous `tracing::warn!` behavior, but with improved
/// structured output for machine parseability.
///
/// # Log Levels
///
/// - `Warning` severity → a `WARN`-level tracing event
/// - `Error` severity → an `ERROR`-level tracing event
/// - `Critical` severity → an `ERROR`-level tracing event with
///   `severity = "critical"`
///
/// # Structured Output
///
/// All fields are output as structured tracing fields:
/// - `severity` - The severity level as a string (`warning`, `error`, `critical`)
/// - `kind` - The violation category as a string (e.g., `frame_sync`, `input_queue`)
/// - `location` - Source file and line number where the violation was detected
/// - `frame` - The frame number as an integer, or "null" if not applicable
/// - `context` - A compact representation of context key-value pairs
///
/// This structured output is compatible with JSON logging formatters
/// (like `tracing-subscriber`'s JSON layer) and log aggregation systems.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TracingObserver;

impl TracingObserver {
    /// Creates a new tracing observer.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Formats the frame as a displayable value.
    /// Returns the frame number for valid frames, or "null" for None/NULL frames.
    fn format_frame(frame: Option<Frame>) -> String {
        match frame {
            None => "null".to_string(),
            Some(f) if f.is_null() => "null".to_string(),
            Some(f) => f.as_i32().to_string(),
        }
    }
}

impl ViolationObserver for TracingObserver {
    fn on_violation(&self, violation: &SpecViolation) {
        let severity = violation.severity.as_str();
        let kind = violation.kind.as_str();
        let location = violation.location;
        let frame_str = Self::format_frame(violation.frame);

        // Format context as a compact key=value string for compatibility
        // with systems that don't support dynamic field expansion
        let context_str = if violation.context.is_empty() {
            "{}".to_string()
        } else {
            let pairs: Vec<String> = violation
                .context
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect();
            format!("{{{}}}", pairs.join(", "))
        };

        // The one log sink the library keeps (#1047): an application that
        // installs this observer asks for violations as tracing events. It
        // calls the `event!` primitive because the level macros are disallowed
        // in clippy.toml.
        match violation.severity {
            ViolationSeverity::Warning => {
                tracing::event!(
                    tracing::Level::WARN,
                    severity,
                    kind,
                    location,
                    frame = %frame_str,
                    context = %context_str,
                    "{}",
                    violation.message
                );
            },
            ViolationSeverity::Error => {
                tracing::event!(
                    tracing::Level::ERROR,
                    severity,
                    kind,
                    location,
                    frame = %frame_str,
                    context = %context_str,
                    "{}",
                    violation.message
                );
            },
            ViolationSeverity::Critical => {
                tracing::event!(
                    tracing::Level::ERROR,
                    severity = "critical",
                    kind,
                    location,
                    frame = %frame_str,
                    context = %context_str,
                    "{}",
                    violation.message
                );
            },
        }
    }
}

/// Built-in observer that collects violations for testing.
///
/// This observer stores all violations in a thread-safe vector,
/// allowing tests to assert on the violations that occurred during
/// an operation.
///
/// # Example
///
/// ```
/// use fortress_rollback::telemetry::{CollectingObserver, ViolationKind, ViolationObserver, SpecViolation, ViolationSeverity};
///
/// let observer = CollectingObserver::new();
///
/// // Simulate a violation being reported
/// observer.on_violation(&SpecViolation::new(
///     ViolationSeverity::Warning,
///     ViolationKind::FrameSync,
///     "test violation",
///     "test.rs:1",
/// ));
///
/// // Check that the violation was collected
/// assert_eq!(observer.violations().len(), 1);
/// assert!(observer.has_violation(ViolationKind::FrameSync));
/// ```
#[derive(Debug, Default)]
pub struct CollectingObserver {
    violations: Mutex<Vec<SpecViolation>>,
}

impl CollectingObserver {
    /// Creates a new collecting observer with an empty violation list.
    #[must_use]
    pub fn new() -> Self {
        Self {
            violations: Mutex::new(Vec::new()),
        }
    }

    /// Returns a copy of all collected violations.
    #[cfg(not(loom))]
    #[must_use]
    pub fn violations(&self) -> Vec<SpecViolation> {
        self.violations.lock().clone()
    }

    /// Returns a copy of all collected violations (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn violations(&self) -> Vec<SpecViolation> {
        self.violations.lock().unwrap().clone()
    }

    /// Returns the number of collected violations.
    #[cfg(not(loom))]
    #[must_use]
    pub fn len(&self) -> usize {
        self.violations.lock().len()
    }

    /// Returns the number of collected violations (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn len(&self) -> usize {
        self.violations.lock().unwrap().len()
    }

    /// Returns true if no violations have been collected.
    #[cfg(not(loom))]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.violations.lock().is_empty()
    }

    /// Returns true if no violations have been collected (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.violations.lock().unwrap().is_empty()
    }

    /// Checks if any violation of the specified kind has been collected.
    #[cfg(not(loom))]
    #[must_use]
    pub fn has_violation(&self, kind: ViolationKind) -> bool {
        self.violations.lock().iter().any(|v| v.kind == kind)
    }

    /// Checks if any violation of the specified kind has been collected (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn has_violation(&self, kind: ViolationKind) -> bool {
        self.violations
            .lock()
            .unwrap()
            .iter()
            .any(|v| v.kind == kind)
    }

    /// Checks if any violation with the specified severity has been collected.
    #[cfg(not(loom))]
    #[must_use]
    pub fn has_severity(&self, severity: ViolationSeverity) -> bool {
        self.violations
            .lock()
            .iter()
            .any(|v| v.severity == severity)
    }

    /// Checks if any violation with the specified severity has been collected (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn has_severity(&self, severity: ViolationSeverity) -> bool {
        self.violations
            .lock()
            .unwrap()
            .iter()
            .any(|v| v.severity == severity)
    }

    /// Returns all violations matching the specified kind.
    #[cfg(not(loom))]
    #[must_use]
    pub fn violations_of_kind(&self, kind: ViolationKind) -> Vec<SpecViolation> {
        self.violations
            .lock()
            .iter()
            .filter(|v| v.kind == kind)
            .cloned()
            .collect()
    }

    /// Returns all violations matching the specified kind (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn violations_of_kind(&self, kind: ViolationKind) -> Vec<SpecViolation> {
        self.violations
            .lock()
            .unwrap()
            .iter()
            .filter(|v| v.kind == kind)
            .cloned()
            .collect()
    }

    /// Returns all violations at or above the specified severity.
    #[cfg(not(loom))]
    #[must_use]
    pub fn violations_at_severity(&self, min_severity: ViolationSeverity) -> Vec<SpecViolation> {
        self.violations
            .lock()
            .iter()
            .filter(|v| v.severity >= min_severity)
            .cloned()
            .collect()
    }

    /// Returns all violations at or above the specified severity (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn violations_at_severity(&self, min_severity: ViolationSeverity) -> Vec<SpecViolation> {
        self.violations
            .lock()
            .unwrap()
            .iter()
            .filter(|v| v.severity >= min_severity)
            .cloned()
            .collect()
    }

    /// Clears all collected violations.
    #[cfg(not(loom))]
    pub fn clear(&self) {
        self.violations.lock().clear();
    }

    /// Clears all collected violations (loom version).
    #[cfg(loom)]
    pub fn clear(&self) {
        self.violations.lock().unwrap().clear();
    }
}

#[cfg(not(loom))]
impl ViolationObserver for CollectingObserver {
    fn on_violation(&self, violation: &SpecViolation) {
        self.violations.lock().push(violation.clone());
    }
}

#[cfg(loom)]
impl ViolationObserver for CollectingObserver {
    fn on_violation(&self, violation: &SpecViolation) {
        self.violations.lock().unwrap().push(violation.clone());
    }
}

/// A composite observer that forwards violations to multiple observers.
///
/// Useful when you want to both log violations and collect them for testing,
/// or when you have multiple monitoring systems.
#[derive(Default)]
pub struct CompositeObserver {
    observers: Vec<Arc<dyn ViolationObserver>>,
}

impl CompositeObserver {
    /// Creates a new composite observer with no child observers.
    #[must_use]
    pub fn new() -> Self {
        Self {
            observers: Vec::new(),
        }
    }

    /// Adds an observer to the composite.
    pub fn add(&mut self, observer: Arc<dyn ViolationObserver>) {
        self.observers.push(observer);
    }

    /// Creates a composite observer from a list of observers.
    #[must_use]
    pub fn from_observers(observers: Vec<Arc<dyn ViolationObserver>>) -> Self {
        Self { observers }
    }
}

impl ViolationObserver for CompositeObserver {
    fn on_violation(&self, violation: &SpecViolation) {
        for observer in &self.observers {
            observer.on_violation(violation);
        }
    }
}

impl std::fmt::Debug for CompositeObserver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompositeObserver")
            .field("num_observers", &self.observers.len())
            .finish()
    }
}

/// Implementation detail for Kani-friendly telemetry macros.
#[cfg(kani)]
#[doc(hidden)]
#[macro_export]
macro_rules! __fortress_borrow_format_args {
    () => {};
    (,) => {};
    ($name:ident = $value:expr $(, $($rest:tt)*)?) => {{
        let _ = &$value;
        $crate::__fortress_borrow_format_args!($($($rest)*)?);
    }};
    ($value:expr $(, $($rest:tt)*)?) => {{
        let _ = &$value;
        $crate::__fortress_borrow_format_args!($($($rest)*)?);
    }};
}

/// Macro for reporting specification violations with location tracking.
///
/// This macro creates a [`SpecViolation`] with the current file and line,
/// and reports it to the global observer (if set) or to a provided observer.
///
/// # Syntax
///
/// ```text
/// report_violation!(severity, kind, "message");
/// report_violation!(severity, kind, "message with {}", format_args);
/// ```
///
/// # Example
///
/// ```
/// use fortress_rollback::{report_violation, telemetry::{ViolationSeverity, ViolationKind}};
///
/// let expected = 10;
/// let actual = 15;
///
/// // Simple usage
/// report_violation!(ViolationSeverity::Warning, ViolationKind::FrameSync,
///     "frame mismatch: expected={}, actual={}", expected, actual);
/// ```
///
/// # Kani (Formal Verification)
///
/// Under `cfg(kani)`, this macro is a true no-op: arguments are borrowed
/// once via `let _ = &…` to keep unused-variable lints quiet, but no
/// `core::fmt::Arguments` value is built. Format-string validation
/// continues to run on every non-Kani build (`cargo build`, `cargo test`,
/// `cargo clippy`), so format-string regressions are still caught at
/// development time. Skipping reporting under Kani does not affect
/// correctness verification — proofs check state, not logging.
#[macro_export]
macro_rules! report_violation {
    // Under Kani, report_violation is a no-op to avoid CBMC state explosion
    // from format!() and tracing infrastructure. Kani proofs verify correctness
    // properties, not logging behavior.

    // Basic: severity, kind, message (no format args)
    ($severity:expr, $kind:expr, $msg:literal) => {{
        #[cfg(not(kani))]
        {
            let violation = $crate::telemetry::SpecViolation::new(
                $severity,
                $kind,
                $msg,
                concat!(file!(), ":", line!()),
            );
            $crate::telemetry::report_to_current_observer(&violation);
        }
        // Under Kani, borrow severity and kind to suppress unused import warnings
        // for ViolationSeverity/ViolationKind, but avoid format!() and tracing
        // which cause CBMC state space explosion.
        #[cfg(kani)]
        {
            let _ = (&$severity, &$kind);
        }
    }};

    // With format args: severity, kind, format, args...
    ($severity:expr, $kind:expr, $fmt:literal, $($arg:tt)+) => {{
        #[cfg(not(kani))]
        {
            let violation = $crate::telemetry::SpecViolation::new(
                $severity,
                $kind,
                format!($fmt, $($arg)+),
                concat!(file!(), ":", line!()),
            );
            $crate::telemetry::report_to_current_observer(&violation);
        }
        // Under Kani, borrow format arguments so non-Copy values are not moved
        // and unused-variable lints stay quiet. Accept `tt` here to preserve
        // the public `format!`-style syntax, including named arguments.
        #[cfg(kani)]
        {
            let _ = (&$severity, &$kind);
            $crate::__fortress_borrow_format_args!($($arg)+);
        }
    }};
}

/// Safely adds a value to a Frame, reporting a violation if overflow would occur.
///
/// Returns the result of checked addition, or the saturated value if overflow occurs.
/// When overflow is detected, a violation is reported with the ArithmeticOverflow kind.
///
/// # Example
///
/// ```ignore
/// use fortress_rollback::{Frame, safe_frame_add};
///
/// let frame = Frame::new(100);
/// let result = safe_frame_add!(frame, 50, "advancing game frame");
/// assert_eq!(result, Frame::new(150));
/// ```
#[macro_export]
macro_rules! safe_frame_add {
    ($frame:expr, $delta:expr, $context:expr) => {{
        let frame: $crate::Frame = $frame;
        let delta: i32 = $delta;
        match frame.checked_add(delta) {
            Some(result) => result,
            None => {
                $crate::report_violation!(
                    $crate::telemetry::ViolationSeverity::Error,
                    $crate::telemetry::ViolationKind::ArithmeticOverflow,
                    "Frame overflow in {}: {} + {} would overflow",
                    $context,
                    frame,
                    delta
                );
                frame.saturating_add(delta)
            },
        }
    }};
}

/// Safely subtracts a value from a Frame, reporting a violation if overflow would occur.
///
/// Returns the result of checked subtraction, or the saturated value if overflow occurs.
/// When overflow is detected, a violation is reported with the ArithmeticOverflow kind.
///
/// # Example
///
/// ```ignore
/// use fortress_rollback::{Frame, safe_frame_sub};
///
/// let frame = Frame::new(100);
/// let result = safe_frame_sub!(frame, 50, "rolling back frame");
/// assert_eq!(result, Frame::new(50));
/// ```
#[macro_export]
macro_rules! safe_frame_sub {
    ($frame:expr, $delta:expr, $context:expr) => {{
        let frame: $crate::Frame = $frame;
        let delta: i32 = $delta;
        match frame.checked_sub(delta) {
            Some(result) => result,
            None => {
                $crate::report_violation!(
                    $crate::telemetry::ViolationSeverity::Error,
                    $crate::telemetry::ViolationKind::ArithmeticOverflow,
                    "Frame underflow in {}: {} - {} would underflow",
                    $context,
                    frame,
                    delta
                );
                frame.saturating_sub(delta)
            },
        }
    }};
}

/// Asserts that no violations have been collected.
///
/// # Panics
///
/// Panics if the observer contains any violations, printing them for debugging.
///
/// # Example
///
/// ```
/// use fortress_rollback::{assert_no_violations, telemetry::CollectingObserver};
///
/// let observer = CollectingObserver::new();
/// // ... run some operations ...
/// assert_no_violations!(observer);
/// ```
#[macro_export]
macro_rules! assert_no_violations {
    ($observer:expr) => {{
        let violations = $observer.violations();
        assert!(
            violations.is_empty(),
            "Expected no violations, but found {}:\n{:#?}",
            violations.len(),
            violations
        );
    }};

    ($observer:expr, $msg:expr) => {{
        let violations = $observer.violations();
        assert!(
            violations.is_empty(),
            "{}\nExpected no violations, but found {}:\n{:#?}",
            $msg,
            violations.len(),
            violations
        );
    }};
}

/// Asserts that a violation of the specified kind was collected.
///
/// # Panics
///
/// Panics if no violation of the specified kind was found.
///
/// # Example
///
/// ```
/// use fortress_rollback::{assert_violation, telemetry::{CollectingObserver, ViolationKind, ViolationObserver, SpecViolation, ViolationSeverity}};
///
/// let observer = CollectingObserver::new();
/// observer.on_violation(&SpecViolation::new(
///     ViolationSeverity::Warning,
///     ViolationKind::FrameSync,
///     "test",
///     "test.rs:1",
/// ));
/// assert_violation!(observer, ViolationKind::FrameSync);
/// ```
#[macro_export]
macro_rules! assert_violation {
    ($observer:expr, $kind:expr) => {{
        assert!(
            $observer.has_violation($kind),
            "Expected violation of kind {:?}, but found: {:#?}",
            $kind,
            $observer.violations()
        );
    }};

    ($observer:expr, $kind:expr, $msg:expr) => {{
        assert!(
            $observer.has_violation($kind),
            "{}\nExpected violation of kind {:?}, but found: {:#?}",
            $msg,
            $kind,
            $observer.violations()
        );
    }};
}

/// Reports a violation to an optional observer, falling back to [`TracingObserver`] if `None`.
///
/// This function is used internally by sessions to report violations through their
/// configured observer, while maintaining backward compatibility with the default
/// tracing-based logging.
///
/// # Arguments
///
/// * `observer` - Optional reference to a violation observer
/// * `violation` - The violation to report
///
/// # Example
///
/// ```
/// use fortress_rollback::telemetry::{
///     report_to_observer, CollectingObserver, SpecViolation, ViolationKind, ViolationSeverity
/// };
/// use std::sync::Arc;
///
/// let observer = Arc::new(CollectingObserver::new());
/// let violation = SpecViolation::new(
///     ViolationSeverity::Warning,
///     ViolationKind::FrameSync,
///     "test message",
///     "test.rs:1",
/// );
///
/// // Report to custom observer
/// report_to_observer(Some(&observer), &violation);
/// assert_eq!(observer.len(), 1);
///
/// // Report with no observer (uses TracingObserver)
/// report_to_observer(None::<&Arc<CollectingObserver>>, &violation);
/// ```
#[cold]
#[inline(never)]
pub fn report_to_observer<O: ViolationObserver + ?Sized>(
    observer: Option<&Arc<O>>,
    violation: &SpecViolation,
) {
    match observer {
        Some(obs) => obs.on_violation(violation),
        None => TracingObserver.on_violation(violation),
    }
}

struct ScopedObserverEntry {
    token: u64,
    observer: Arc<dyn ViolationObserver>,
}

#[derive(Default)]
struct ScopedObserverStack {
    next_token: u64,
    entries: Vec<ScopedObserverEntry>,
}

impl ScopedObserverStack {
    fn push(&mut self, observer: Arc<dyn ViolationObserver>) -> u64 {
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1);
        // alloc-bound: scoped observer stack depth is bounded by same-thread
        // nested observer scopes; every entry is removed by its guard's Drop.
        self.entries.push(ScopedObserverEntry { token, observer });
        token
    }

    fn remove(&mut self, token: u64) -> Option<ScopedObserverEntry> {
        let position = self
            .entries
            .iter()
            .rposition(|entry| entry.token == token)?;
        Some(self.entries.remove(position))
    }

    fn current_observer(&self) -> Option<Arc<dyn ViolationObserver>> {
        self.entries.last().map(|entry| Arc::clone(&entry.observer))
    }
}

fn report_scoped_observer_drop_failure() {
    TracingObserver.on_violation(&SpecViolation::new(
        ViolationSeverity::Critical,
        ViolationKind::InternalError,
        "scoped observer guard could not borrow the thread-local observer stack during drop",
        concat!(file!(), ":", line!()),
    ));
}

thread_local! {
    /// Per-thread stack of violation observers installed for the duration of a
    /// session method call.
    ///
    /// The [`report_violation!`] macro consults the **top** of this stack via
    /// [`report_to_current_observer`], falling back to [`TracingObserver`] when
    /// it is empty. This is the ambient-context shim that lets a session route
    /// `report_violation!` calls — emitted by low-level components
    /// (`input_queue`, `sync_layer`, `protocol`, …) that hold no reference to the
    /// session — to its configured [`ViolationObserver`] without threading the
    /// observer through every one of the hundreds of call sites. A session
    /// installs its observer with [`push_violation_observer`] at the top of each
    /// public entry point (e.g. `advance_frame`, `poll_remote_clients`) and the
    /// returned [`ScopedObserverGuard`] uninstalls it when the call returns.
    ///
    /// Thread-local, so it is parallel-test-safe and never observed across
    /// threads; a violation emitted on a thread with no installed observer (e.g.
    /// a background socket thread) routes to `TracingObserver` exactly as before.
    static CURRENT_OBSERVER: RefCell<ScopedObserverStack> = RefCell::new(ScopedObserverStack::default());
}

/// RAII guard returned by [`push_violation_observer`]. Removes the installed
/// observer from the current thread's scoped-observer stack when dropped.
///
/// Guards normally drop in reverse install order (the natural LIFO order of
/// stack-allocated `let _guard = …` bindings), which sessions get by holding the
/// guard as a local for the duration of a single method call. Out-of-order drops
/// on the same thread remove that guard's own observer entry rather than popping
/// an unrelated nested observer. The guard is intentionally **not** `Send`/`Sync`:
/// moving it to another thread would remove from the wrong thread's stack.
///
/// # Compile-time thread affinity
///
/// A guard cannot be moved to another thread:
///
/// ```compile_fail
/// use fortress_rollback::telemetry::{
///     push_violation_observer, CollectingObserver, ViolationObserver,
/// };
/// use std::sync::Arc;
///
/// let observer: Arc<dyn ViolationObserver> = Arc::new(CollectingObserver::new());
/// let guard = push_violation_observer(observer);
/// let _handle = std::thread::spawn(move || drop(guard));
/// ```
///
/// A guard also cannot be shared with another thread by reference:
///
/// ```compile_fail
/// use fortress_rollback::telemetry::{
///     push_violation_observer, CollectingObserver, ViolationObserver,
/// };
/// use std::sync::Arc;
///
/// let observer: Arc<dyn ViolationObserver> = Arc::new(CollectingObserver::new());
/// let guard = push_violation_observer(observer);
/// std::thread::scope(|scope| {
///     scope.spawn(|| {
///         let _guard_ref = &guard;
///     });
/// });
/// ```
#[must_use = "the scoped observer is uninstalled as soon as this guard is dropped"]
pub struct ScopedObserverGuard {
    token: u64,
    // Make the guard `!Send` + `!Sync` so it cannot leave the installing thread.
    _not_send: PhantomData<Rc<()>>,
}

impl Drop for ScopedObserverGuard {
    fn drop(&mut self) {
        let removed = CURRENT_OBSERVER.try_with(|stack| {
            if let Ok(mut stack) = stack.try_borrow_mut() {
                stack.remove(self.token)
            } else {
                report_scoped_observer_drop_failure();
                None
            }
        });
        let removed = removed.unwrap_or(None);
        drop(removed);
    }
}

impl std::fmt::Debug for ScopedObserverGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScopedObserverGuard").finish()
    }
}

/// Installs `observer` as the current thread's scoped violation observer until
/// the returned [`ScopedObserverGuard`] is dropped.
///
/// While installed, the [`report_violation!`] macro routes violations to
/// `observer` instead of the default [`TracingObserver`]. Installs nest: each
/// call pushes onto a per-thread stack and the **innermost** observer receives
/// violations; dropping a guard removes that guard's observer, so normal LIFO
/// drops restore the previously-installed observer and same-thread out-of-order
/// drops leave newer observers active. This is the mechanism behind
/// [`SessionBuilder::with_violation_observer`] for `P2PSession`,
/// `SyncTestSession`, and `SpectatorSession`.
///
/// [`SessionBuilder::with_violation_observer`]: crate::SessionBuilder::with_violation_observer
///
/// # Example
///
/// ```
/// use fortress_rollback::{report_violation, telemetry::{
///     push_violation_observer, CollectingObserver, ViolationKind, ViolationSeverity,
/// }};
/// use std::sync::Arc;
///
/// let observer = Arc::new(CollectingObserver::new());
/// {
///     let _guard = push_violation_observer(observer.clone());
///     report_violation!(ViolationSeverity::Warning, ViolationKind::FrameSync, "scoped");
/// }
/// assert_eq!(observer.len(), 1);
/// ```
pub fn push_violation_observer(observer: Arc<dyn ViolationObserver>) -> ScopedObserverGuard {
    let token = CURRENT_OBSERVER.with(|stack| stack.borrow_mut().push(observer));
    ScopedObserverGuard {
        token,
        _not_send: PhantomData,
    }
}

/// Routes `violation` to the current thread's installed scoped observer (the top
/// of the [`push_violation_observer`] stack), or to [`TracingObserver`] when no
/// observer is installed.
///
/// This is the dispatch target of the [`report_violation!`] macro. The active
/// observer's `Arc` is cloned out and the thread-local borrow released **before**
/// `on_violation` is invoked, so an observer whose `on_violation` itself calls
/// `report_violation!` cannot trigger a `RefCell` double-borrow.
#[cold]
#[inline(never)]
pub fn report_to_current_observer(violation: &SpecViolation) {
    let current = CURRENT_OBSERVER.with(|stack| stack.borrow().current_observer());
    match current {
        Some(observer) => observer.on_violation(violation),
        None => TracingObserver.on_violation(violation),
    }
}

/// Macro for reporting specification violations through a session's observer.
///
/// This macro is similar to [`report_violation!`], but allows specifying an
/// optional observer. If the observer is `None`, it falls back to the default
/// [`TracingObserver`].
///
/// # Syntax
///
/// ```text
/// report_violation_to!(observer, severity, kind, "message");
/// report_violation_to!(observer, severity, kind, "message with {}", format_args);
/// ```
///
/// # Example
///
/// ```
/// use fortress_rollback::{report_violation_to, telemetry::{ViolationSeverity, ViolationKind, CollectingObserver, ViolationObserver}};
/// use std::sync::Arc;
///
/// let observer: Option<Arc<dyn ViolationObserver>> = Some(Arc::new(CollectingObserver::new()));
///
/// report_violation_to!(&observer, ViolationSeverity::Warning, ViolationKind::FrameSync,
///     "frame mismatch: expected={}, actual={}", 10, 15);
/// ```
#[macro_export]
macro_rules! report_violation_to {
    // Basic: observer, severity, kind, message (no format args)
    ($observer:expr, $severity:expr, $kind:expr, $msg:literal) => {{
        #[cfg(not(kani))]
        {
            let violation = $crate::telemetry::SpecViolation::new(
                $severity,
                $kind,
                $msg,
                concat!(file!(), ":", line!()),
            );
            $crate::telemetry::report_to_observer($observer.as_ref(), &violation);
        }
        #[cfg(kani)]
        {
            let _ = (&$observer, &$severity, &$kind);
        }
    }};

    // With format args: observer, severity, kind, format, args...
    ($observer:expr, $severity:expr, $kind:expr, $fmt:literal, $($arg:tt)+) => {{
        #[cfg(not(kani))]
        {
            let violation = $crate::telemetry::SpecViolation::new(
                $severity,
                $kind,
                format!($fmt, $($arg)+),
                concat!(file!(), ":", line!()),
            );
            $crate::telemetry::report_to_observer($observer.as_ref(), &violation);
        }
        // Under Kani, borrow format arguments so non-Copy values are not moved
        // and unused-variable lints stay quiet. Accept `tt` here to preserve
        // the public `format!`-style syntax, including named arguments.
        #[cfg(kani)]
        {
            let _ = (&$observer, &$severity, &$kind);
            $crate::__fortress_borrow_format_args!($($arg)+);
        }
    }};
}

// ==========================================
// Runtime Invariant Checking
// ==========================================

/// Result of an invariant check.
///
/// Contains information about what invariant was violated and any
/// additional context for debugging.
///
/// # Serialization
///
/// This type implements `serde::Serialize` for structured JSON output.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InvariantViolation {
    /// Name of the type whose invariant was violated.
    pub type_name: &'static str,
    /// Description of the violated invariant.
    pub invariant: String,
    /// Additional diagnostic context.
    pub details: Option<String>,
}

impl InvariantViolation {
    /// Creates a new invariant violation.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn new(type_name: &'static str, invariant: impl Into<String>) -> Self {
        Self {
            type_name,
            invariant: invariant.into(),
            details: None,
        }
    }

    /// Adds additional details to the violation.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn with_details(mut self, details: impl Into<String>) -> Self {
        self.details = Some(details.into());
        self
    }

    /// Adds checksum mismatch details to the violation.
    ///
    /// This is a specialized method for desync detection that encapsulates
    /// the formatting internally, keeping the call site clean.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn with_checksum_mismatch(
        mut self,
        frame: Frame,
        player_handle: PlayerHandle,
        local_checksum: u128,
        remote_checksum: u128,
    ) -> Self {
        use std::fmt::Write;
        let mut details = String::new();
        // Ignore write error since we're writing to a String
        let _ = write!(
            details,
            "Desync at frame {} with player {}: local={:#x}, remote={:#x}",
            frame,
            player_handle.as_usize(),
            local_checksum,
            remote_checksum
        );
        self.details = Some(details);
        self
    }

    /// Adds input queue index and nested violation details.
    ///
    /// This method encapsulates the formatting pattern for input queue invariant
    /// violations, providing a consistent API across call sites.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn with_input_queue_index(mut self, index: usize, nested_violation: String) -> Self {
        use std::fmt::Write;
        let mut details = String::new();
        // Ignore write error since we're writing to a String
        let _ = write!(details, "input_queue[{}]: {}", index, nested_violation);
        self.details = Some(details);
        self
    }

    /// Adds a single field name and value as details.
    ///
    /// This method encapsulates the common pattern of reporting a single
    /// field's value when an invariant is violated.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn with_field_value(mut self, field: &str, value: impl std::fmt::Display) -> Self {
        use std::fmt::Write;
        let mut details = String::new();
        // Ignore write error since we're writing to a String
        let _ = write!(details, "{}={}", field, value);
        self.details = Some(details);
        self
    }

    /// Adds bounds violation details showing the actual value and valid range.
    ///
    /// This method encapsulates the common pattern of reporting when a value
    /// is outside its expected bounds.
    #[cold]
    #[inline(never)]
    #[must_use]
    pub fn with_bounds_violation(
        mut self,
        name: &str,
        actual: impl std::fmt::Display,
        min: impl std::fmt::Display,
        max: impl std::fmt::Display,
    ) -> Self {
        use std::fmt::Write;
        let mut details = String::new();
        // Ignore write error since we're writing to a String
        let _ = write!(
            details,
            "{}={}, valid_range=[{}, {}]",
            name, actual, min, max
        );
        self.details = Some(details);
        self
    }

    /// Serializes this violation to compact JSON while preserving errors.
    ///
    /// # Errors
    ///
    /// Returns [`JsonSerializationError`] if serialization fails or the exact
    /// output buffer cannot be reserved.
    #[cfg(feature = "json")]
    pub fn try_to_json(&self) -> Result<String, JsonSerializationError> {
        serialize_json(self, JsonStyle::Compact)
    }

    /// Serializes this violation to a compact JSON string.
    ///
    /// This compatibility wrapper returns `None` for any error from
    /// [`try_to_json`](Self::try_to_json).
    #[cfg(feature = "json")]
    #[must_use]
    pub fn to_json(&self) -> Option<String> {
        self.try_to_json().ok()
    }

    /// Serializes this violation to pretty-printed JSON while preserving errors.
    ///
    /// # Errors
    ///
    /// Returns [`JsonSerializationError`] if serialization fails or the exact
    /// output buffer cannot be reserved.
    #[cfg(feature = "json")]
    pub fn try_to_json_pretty(&self) -> Result<String, JsonSerializationError> {
        serialize_json(self, JsonStyle::Pretty)
    }

    /// Serializes this violation to a pretty-printed JSON string.
    ///
    /// This compatibility wrapper returns `None` for any error from
    /// [`try_to_json_pretty`](Self::try_to_json_pretty).
    #[cfg(feature = "json")]
    #[must_use]
    pub fn to_json_pretty(&self) -> Option<String> {
        self.try_to_json_pretty().ok()
    }
}

impl std::fmt::Display for InvariantViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.type_name, self.invariant)?;
        if let Some(details) = &self.details {
            write!(f, " ({})", details)?;
        }
        Ok(())
    }
}

/// Trait for types that maintain internal invariants.
///
/// Types implementing this trait can have their invariants checked at runtime
/// during debug builds or when the `paranoid` feature is enabled.
///
/// # Example
///
/// ```
/// use fortress_rollback::telemetry::{InvariantChecker, InvariantViolation};
///
/// struct BoundedCounter {
///     value: u32,
///     max: u32,
/// }
///
/// impl InvariantChecker for BoundedCounter {
///     fn check_invariants(&self) -> Result<(), InvariantViolation> {
///         if self.value > self.max {
///             return Err(InvariantViolation::new(
///                 "BoundedCounter",
///                 "value exceeds maximum",
///             ).with_details(format!("value={}, max={}", self.value, self.max)));
///         }
///         Ok(())
///     }
/// }
/// ```
pub trait InvariantChecker {
    /// Checks that all invariants of this type are satisfied.
    ///
    /// Returns `Ok(())` if all invariants hold, or an `InvariantViolation`
    /// describing the first broken invariant.
    fn check_invariants(&self) -> Result<(), InvariantViolation>;
}

/// Macro for conditionally checking invariants in debug builds.
///
/// This macro expands to an invariant check in debug builds but compiles
/// to nothing in release builds, unless the `paranoid` feature is enabled.
///
/// # Syntax
///
/// ```text
/// debug_check_invariants!(expr);
/// debug_check_invariants!(expr, "context message");
/// ```
///
/// # Example
///
/// ```ignore
/// use fortress_rollback::{debug_check_invariants, telemetry::InvariantChecker};
///
/// fn process<T: InvariantChecker>(item: &T) {
///     // Check invariants at entry in debug builds
///     debug_check_invariants!(item, "before processing");
///
///     // ... do work ...
///
///     // Check invariants at exit in debug builds
///     debug_check_invariants!(item, "after processing");
/// }
/// ```
#[macro_export]
#[cfg(any(debug_assertions, feature = "paranoid"))]
macro_rules! debug_check_invariants {
    ($expr:expr) => {{
        use $crate::telemetry::InvariantChecker as _;
        if let Err(violation) = $expr.check_invariants() {
            $crate::report_violation!(
                $crate::telemetry::ViolationSeverity::Critical,
                $crate::telemetry::ViolationKind::Invariant,
                "{}",
                violation
            );
        }
    }};

    ($expr:expr, $context:expr) => {{
        use $crate::telemetry::InvariantChecker as _;
        if let Err(violation) = $expr.check_invariants() {
            $crate::report_violation!(
                $crate::telemetry::ViolationSeverity::Critical,
                $crate::telemetry::ViolationKind::Invariant,
                "{} [context: {}]",
                violation,
                $context
            );
        }
    }};
}

/// No-op version for release builds without `paranoid` feature.
///
/// The arguments are referenced inside a statically-dead `if false` block so a
/// caller binding used *only* by this macro is not flagged `unused_variables`
/// under the crate's `#![deny(warnings)]` (see `src/lib.rs`). The dead block is
/// removed by codegen, so the release no-op stays truly zero-cost: `$expr` is
/// referenced for the lint but never evaluated, preserving the macro's contract
/// of doing no work in release.
#[macro_export]
#[cfg(not(any(debug_assertions, feature = "paranoid")))]
macro_rules! debug_check_invariants {
    ($expr:expr) => {{
        if false {
            let _ = &$expr;
        }
    }};
    ($expr:expr, $context:expr) => {{
        if false {
            let _ = (&$expr, &$context);
        }
    }};
}

/// Macro for checking invariants and panicking if violated (debug only).
///
/// Unlike [`debug_check_invariants!`], this macro will panic if an invariant
/// is violated, making it suitable for critical invariants where continuing
/// would cause undefined behavior.
///
/// # Example
///
/// ```ignore
/// use fortress_rollback::{assert_invariants, telemetry::InvariantChecker};
///
/// fn critical_operation<T: InvariantChecker>(item: &mut T) {
///     assert_invariants!(item); // Panics if invariant broken
///     // ... proceed knowing invariants hold ...
/// }
/// ```
#[macro_export]
#[cfg(any(debug_assertions, feature = "paranoid"))]
macro_rules! assert_invariants {
    ($expr:expr) => {{
        use $crate::telemetry::InvariantChecker as _;
        if let Err(violation) = $expr.check_invariants() {
            panic!("Invariant violation: {}", violation);
        }
    }};

    ($expr:expr, $context:expr) => {{
        use $crate::telemetry::InvariantChecker as _;
        if let Err(violation) = $expr.check_invariants() {
            panic!("Invariant violation ({}): {}", $context, violation);
        }
    }};
}

/// No-op version for release builds without `paranoid` feature.
///
/// # Note
///
/// This macro is a no-op in release builds to avoid the overhead of invariant
/// checking in production. If you need to check invariants in production without
/// panicking, use [`try_check_invariants!`] instead, which returns a `Result`.
#[macro_export]
#[cfg(not(any(debug_assertions, feature = "paranoid")))]
macro_rules! assert_invariants {
    // See the release `debug_check_invariants!` no-op above: the `if false`
    // block references the arguments for the `unused_variables` lint without
    // evaluating them, keeping the release no-op zero-cost under
    // `#![deny(warnings)]`.
    ($expr:expr) => {{
        if false {
            let _ = &$expr;
        }
    }};
    ($expr:expr, $context:expr) => {{
        if false {
            let _ = (&$expr, &$context);
        }
    }};
}

/// Macro for checking invariants and returning a Result.
///
/// Unlike [`assert_invariants!`], this macro does not panic. Instead, it returns
/// `Ok(())` if invariants hold, or `Err(violation_message)` if they are violated.
/// This is suitable for production code where you want to handle invariant
/// violations gracefully without panicking.
///
/// Unlike [`debug_check_invariants!`], this macro is not gated behind debug_assertions
/// and will always execute in both debug and release builds.
///
/// # Example
///
/// ```ignore
/// use fortress_rollback::{try_check_invariants, telemetry::InvariantChecker};
///
/// fn validate_state<T: InvariantChecker>(item: &T) -> Result<(), String> {
///     try_check_invariants!(item)?;
///     Ok(())
/// }
///
/// fn process_with_validation<T: InvariantChecker>(item: &T) -> Result<(), String> {
///     // Check invariants and handle failure gracefully
///     if let Err(violation) = try_check_invariants!(item) {
///         // Log and recover instead of panicking
///         eprintln!("Warning: invariant violation: {}", violation);
///         return Err(violation);
///     }
///     // Continue processing...
///     Ok(())
/// }
/// ```
#[macro_export]
macro_rules! try_check_invariants {
    ($expr:expr) => {{
        #[allow(unused_imports)]
        use $crate::telemetry::InvariantChecker as _;
        $expr.check_invariants()
    }};

    ($expr:expr, $context:expr) => {{
        #[allow(unused_imports)]
        use $crate::telemetry::InvariantChecker as _;
        $expr
            .check_invariants()
            .map_err(|violation| format!("{} [context: {}]", violation, $context))
    }};
}

// ==========================================
// Session Telemetry
// ==========================================

/// Observer for session performance telemetry.
///
/// Follows the same pattern as [`ViolationObserver`] — implement this trait
/// and pass it via [`SessionBuilder::with_telemetry()`] to receive structured
/// performance data during a P2P session.
///
/// All methods have default no-op implementations. Override only the events
/// you care about.
///
/// # Example
///
/// ```
/// use fortress_rollback::telemetry::SessionTelemetry;
/// use fortress_rollback::{Frame, PlayerHandle};
/// use fortress_rollback::NetworkStats;
///
/// struct MyTelemetry;
///
/// impl SessionTelemetry for MyTelemetry {
///     fn on_rollback(&self, depth: usize, frame: Frame) {
///         println!("Rollback of {depth} frames at {frame}");
///     }
/// }
/// ```
///
/// [`SessionBuilder::with_telemetry()`]: crate::sessions::builder::SessionBuilder::with_telemetry
#[cfg(feature = "sync-send")]
pub trait SessionTelemetry: Send + Sync {
    /// Called when a rollback occurs.
    ///
    /// `depth` is the number of frames rolled back, `frame` is the frame
    /// that was loaded (the target of the rollback).
    fn on_rollback(&self, depth: usize, frame: Frame) {
        let _ = (depth, frame);
    }

    /// Called when a predicted input turns out to be wrong for a player.
    fn on_prediction_miss(&self, player: PlayerHandle, frame: Frame) {
        let _ = (player, frame);
    }

    /// Called periodically with network statistics for a peer.
    fn on_network_stats(&self, player: PlayerHandle, stats: &NetworkStats) {
        let _ = (player, stats);
    }

    /// Called each time the session advances a frame.
    fn on_frame_advance(&self, frame: Frame) {
        let _ = frame;
    }
}

/// Observer for session performance telemetry.
///
/// Follows the same pattern as [`ViolationObserver`] — implement this trait
/// and pass it via [`SessionBuilder::with_telemetry()`] to receive structured
/// performance data during a P2P session.
///
/// All methods have default no-op implementations. Override only the events
/// you care about.
///
/// [`SessionBuilder::with_telemetry()`]: crate::sessions::builder::SessionBuilder::with_telemetry
#[cfg(not(feature = "sync-send"))]
pub trait SessionTelemetry {
    /// Called when a rollback occurs.
    ///
    /// `depth` is the number of frames rolled back, `frame` is the frame
    /// that was loaded (the target of the rollback).
    fn on_rollback(&self, depth: usize, frame: Frame) {
        let _ = (depth, frame);
    }

    /// Called when a predicted input turns out to be wrong for a player.
    fn on_prediction_miss(&self, player: PlayerHandle, frame: Frame) {
        let _ = (player, frame);
    }

    /// Called periodically with network statistics for a peer.
    fn on_network_stats(&self, player: PlayerHandle, stats: &NetworkStats) {
        let _ = (player, stats);
    }

    /// Called each time the session advances a frame.
    fn on_frame_advance(&self, frame: Frame) {
        let _ = frame;
    }
}

/// Structured telemetry event for collecting and inspecting.
///
/// Each variant corresponds to a method on [`SessionTelemetry`], capturing
/// all the arguments for later inspection.
///
/// # Example
///
/// ```
/// use fortress_rollback::telemetry::{TelemetryEvent, CollectingTelemetry, SessionTelemetry};
/// use fortress_rollback::Frame;
///
/// let telemetry = CollectingTelemetry::new();
/// telemetry.on_frame_advance(Frame::new(10));
///
/// let events = telemetry.events();
/// assert_eq!(events.len(), 1);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TelemetryEvent {
    /// A rollback occurred.
    Rollback {
        /// Number of frames rolled back.
        depth: usize,
        /// The frame that was loaded.
        frame: Frame,
    },
    /// A predicted input was incorrect.
    PredictionMiss {
        /// The player whose prediction was wrong.
        player: PlayerHandle,
        /// The frame at which the misprediction occurred.
        frame: Frame,
    },
    /// Network statistics received for a peer.
    NetworkStatsUpdate {
        /// The player the stats are for.
        player: PlayerHandle,
        /// The network statistics snapshot.
        stats: NetworkStats,
    },
    /// A frame was advanced.
    FrameAdvance {
        /// The frame that was just advanced to.
        frame: Frame,
    },
}

impl std::fmt::Display for TelemetryEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rollback { depth, frame } => {
                write!(f, "Rollback({depth} frames to {frame})")
            },
            Self::PredictionMiss { player, frame } => {
                write!(f, "PredictionMiss(player={player}, frame={frame})")
            },
            Self::NetworkStatsUpdate { player, stats } => {
                write!(f, "NetworkStatsUpdate(player={player}, {stats})")
            },
            Self::FrameAdvance { frame } => write!(f, "FrameAdvance({frame})"),
        }
    }
}

/// Built-in telemetry observer that collects events for testing.
///
/// This observer stores all telemetry events in a thread-safe vector,
/// allowing tests to assert on events that occurred during a session.
///
/// # Example
///
/// ```
/// use fortress_rollback::telemetry::{CollectingTelemetry, SessionTelemetry};
/// use fortress_rollback::Frame;
///
/// let telemetry = CollectingTelemetry::new();
///
/// // Simulate telemetry events
/// telemetry.on_rollback(3, Frame::new(10));
/// telemetry.on_frame_advance(Frame::new(13));
///
/// assert_eq!(telemetry.len(), 2);
/// assert_eq!(telemetry.rollbacks().len(), 1);
/// ```
#[derive(Debug, Default)]
pub struct CollectingTelemetry {
    events: Mutex<Vec<TelemetryEvent>>,
}

impl CollectingTelemetry {
    /// Creates a new collecting telemetry observer with an empty event list.
    #[must_use]
    pub fn new() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
        }
    }

    /// Returns a copy of all collected events.
    #[cfg(not(loom))]
    #[must_use]
    pub fn events(&self) -> Vec<TelemetryEvent> {
        self.events.lock().clone()
    }

    /// Returns a copy of all collected events (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn events(&self) -> Vec<TelemetryEvent> {
        self.events.lock().unwrap().clone()
    }

    /// Returns the number of collected events.
    #[cfg(not(loom))]
    #[must_use]
    pub fn len(&self) -> usize {
        self.events.lock().len()
    }

    /// Returns the number of collected events (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn len(&self) -> usize {
        self.events.lock().unwrap().len()
    }

    /// Returns true if no events have been collected.
    #[cfg(not(loom))]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.lock().is_empty()
    }

    /// Returns true if no events have been collected (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.lock().unwrap().is_empty()
    }

    /// Returns all rollback events.
    #[cfg(not(loom))]
    #[must_use]
    pub fn rollbacks(&self) -> Vec<TelemetryEvent> {
        self.events
            .lock()
            .iter()
            .filter(|e| matches!(e, TelemetryEvent::Rollback { .. }))
            .copied()
            .collect()
    }

    /// Returns all rollback events (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn rollbacks(&self) -> Vec<TelemetryEvent> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, TelemetryEvent::Rollback { .. }))
            .copied()
            .collect()
    }

    /// Returns all prediction miss events.
    #[cfg(not(loom))]
    #[must_use]
    pub fn prediction_misses(&self) -> Vec<TelemetryEvent> {
        self.events
            .lock()
            .iter()
            .filter(|e| matches!(e, TelemetryEvent::PredictionMiss { .. }))
            .copied()
            .collect()
    }

    /// Returns all prediction miss events (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn prediction_misses(&self) -> Vec<TelemetryEvent> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, TelemetryEvent::PredictionMiss { .. }))
            .copied()
            .collect()
    }

    /// Returns all network stats update events.
    #[cfg(not(loom))]
    #[must_use]
    pub fn network_stats_updates(&self) -> Vec<TelemetryEvent> {
        self.events
            .lock()
            .iter()
            .filter(|e| matches!(e, TelemetryEvent::NetworkStatsUpdate { .. }))
            .copied()
            .collect()
    }

    /// Returns all network stats update events (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn network_stats_updates(&self) -> Vec<TelemetryEvent> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, TelemetryEvent::NetworkStatsUpdate { .. }))
            .copied()
            .collect()
    }

    /// Returns all frame advance events.
    #[cfg(not(loom))]
    #[must_use]
    pub fn frame_advances(&self) -> Vec<TelemetryEvent> {
        self.events
            .lock()
            .iter()
            .filter(|e| matches!(e, TelemetryEvent::FrameAdvance { .. }))
            .copied()
            .collect()
    }

    /// Returns all frame advance events (loom version).
    #[cfg(loom)]
    #[must_use]
    pub fn frame_advances(&self) -> Vec<TelemetryEvent> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, TelemetryEvent::FrameAdvance { .. }))
            .copied()
            .collect()
    }

    /// Clears all collected events.
    #[cfg(not(loom))]
    pub fn clear(&self) {
        self.events.lock().clear();
    }

    /// Clears all collected events (loom version).
    #[cfg(loom)]
    pub fn clear(&self) {
        self.events.lock().unwrap().clear();
    }
}

#[cfg(not(loom))]
impl SessionTelemetry for CollectingTelemetry {
    fn on_rollback(&self, depth: usize, frame: Frame) {
        self.events
            .lock()
            .push(TelemetryEvent::Rollback { depth, frame });
    }

    fn on_prediction_miss(&self, player: PlayerHandle, frame: Frame) {
        self.events
            .lock()
            .push(TelemetryEvent::PredictionMiss { player, frame });
    }

    fn on_network_stats(&self, player: PlayerHandle, stats: &NetworkStats) {
        self.events.lock().push(TelemetryEvent::NetworkStatsUpdate {
            player,
            stats: *stats,
        });
    }

    fn on_frame_advance(&self, frame: Frame) {
        self.events
            .lock()
            .push(TelemetryEvent::FrameAdvance { frame });
    }
}

#[cfg(loom)]
impl SessionTelemetry for CollectingTelemetry {
    fn on_rollback(&self, depth: usize, frame: Frame) {
        self.events
            .lock()
            .unwrap()
            .push(TelemetryEvent::Rollback { depth, frame });
    }

    fn on_prediction_miss(&self, player: PlayerHandle, frame: Frame) {
        self.events
            .lock()
            .unwrap()
            .push(TelemetryEvent::PredictionMiss { player, frame });
    }

    fn on_network_stats(&self, player: PlayerHandle, stats: &NetworkStats) {
        self.events
            .lock()
            .unwrap()
            .push(TelemetryEvent::NetworkStatsUpdate {
                player,
                stats: *stats,
            });
    }

    fn on_frame_advance(&self, frame: Frame) {
        self.events
            .lock()
            .unwrap()
            .push(TelemetryEvent::FrameAdvance { frame });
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
