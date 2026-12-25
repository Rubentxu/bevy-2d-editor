//! Canonical shared caps (TASK-284; audit Baja 13).
//!
//! Several limits were historically spelled out as literals or
//! per-crate constants with different names for the same value
//! (the 50-entry recent-change-set buffer existed only in prose;
//! the 1 MiB byte budgets were re-declared in five places). The
//! values now live here once, in `editor-model`, and every consumer
//! derives its site-specific constant from these definitions, so
//! each cap has exactly one literal to change.
//!
//! Deliberately NOT unified here: `crate::logic_activation::LOGIC_ACTIVATION_RING_CAP`
//! and `crate::runtime_delta::RUNTIME_DELTA_BUFFER_CAP` both happen
//! to be 64 but are independent policies (logic-activation events,
//! ADR-0052 §6, vs play-mode runtime deltas, D6) with separate
//! specs; each keeps its own definition next to its type.

/// One mebibyte, in bytes: the base unit of the 1 MiB caps below.
pub const ONE_MIB_BYTES: usize = 1024 * 1024;

/// Hard cap for one generated candidate, in bytes (1 MiB).
///
/// Single ceiling shared by the native generator class, the
/// sandbox artifact channel (same cap as native, by design), the
/// asset-factory candidate cap and the code-mode harness artifact
/// transfer default.
pub const MAX_CANDIDATE_BYTES: usize = ONE_MIB_BYTES;

/// Maximum accepted scene-document size, in bytes (1 MiB;
/// `scene.save` over MCP). Distinct policy from
/// [`MAX_CANDIDATE_BYTES`]; kept as its own named constant.
pub const MAX_DOCUMENT_BYTES: usize = ONE_MIB_BYTES;

/// Maximum accepted replay JSON size, in bytes (8 MiB;
/// `playtest.*` over MCP/SDK). Distinct policy from
/// [`MAX_DOCUMENT_BYTES`]; kept as its own named constant.
pub const MAX_REPLAY_BYTES: usize = 8 * ONE_MIB_BYTES;

/// Maximum accepted program-file size, in bytes (1 MiB;
/// code-mode program uploads). Distinct policy from
/// [`MAX_CANDIDATE_BYTES`]; kept as its own named constant.
pub const MAX_PROGRAM_BYTES: usize = ONE_MIB_BYTES;

/// Maximum recent change-set summaries retained per scene path.
pub const RECENT_CHANGE_SETS_CAP: usize = 50;
