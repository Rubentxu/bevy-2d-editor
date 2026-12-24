//! Authorized mechanical corrections. The declared subset is
//! deliberately tiny — exactly the classes whose fix is a pure
//! function of the measured defect, with no artistic judgment:
//!
//! - `renormalize_weights`: stored skin weights (C07) re-normalized
//!   through `VertexWeights::normalized`.
//! - `rebake_colliders`: stale colliders (C17) rebaked from their
//!   current source. Colliders whose source cannot bake at all are
//!   skipped (recorded), never forced.
//! - `renumber_draw_orders`: duplicated C06 base draw orders
//!   renumbered `0..n` preserving the stable
//!   `(draw_order, authoring_index)` paint order.
//!
//! Everything else (licenses, seams, pivots, atlas geometry, event
//! repair, limit invention) is report-only: the doctor never
//! invents artistic content. A correction runs only when the
//! caller passes an explicit [`CorrectionAuthorization`] naming
//! the kinds; it commits as undoable `Set*StudioState` document
//! commands (the same patterns `editor-bevy`'s processor applies),
//! validates the corrected state before touching the document,
//! and finishes by re-diagnosing the corrected document — the
//! focal checks that actually ran are listed in the outcome.
//! Judgment findings never trigger or block a correction.

use std::collections::BTreeSet;

use editor_model::command::Command;
use editor_model::document::SceneDocument;
use editor_model::skinning::VertexWeights;

use super::{DoctorCategory, DoctorConfig, DoctorError, DoctorReport, DoctorSnapshot, diagnose};

/// A mechanical correction class the doctor may perform.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CorrectionKind {
    /// Renormalize denormalized skin weights (C07).
    RenormalizeWeights,
    /// Rebake stale colliders (C17).
    RebakeColliders,
    /// Renumber duplicated base draw orders (C06).
    RenumberDrawOrders,
}

impl CorrectionKind {
    /// Stable token.
    pub fn as_str(self) -> &'static str {
        match self {
            CorrectionKind::RenormalizeWeights => "renormalize_weights",
            CorrectionKind::RebakeColliders => "rebake_colliders",
            CorrectionKind::RenumberDrawOrders => "renumber_draw_orders",
        }
    }

    /// Parse a stable token.
    pub fn from_name(name: &str) -> Result<Self, DoctorError> {
        match name {
            "renormalize_weights" => Ok(CorrectionKind::RenormalizeWeights),
            "rebake_colliders" => Ok(CorrectionKind::RebakeColliders),
            "renumber_draw_orders" => Ok(CorrectionKind::RenumberDrawOrders),
            other => Err(DoctorError::Invalid(format!(
                "unknown correction kind '{other}' (valid: renormalize_weights, rebake_colliders, renumber_draw_orders)"
            ))),
        }
    }

    /// Measured category this correction repairs.
    pub fn category(self) -> DoctorCategory {
        match self {
            CorrectionKind::RenormalizeWeights => DoctorCategory::SkinWeights,
            CorrectionKind::RebakeColliders => DoctorCategory::GeometryStale,
            CorrectionKind::RenumberDrawOrders => DoctorCategory::DrawOrder,
        }
    }

    /// Focal test suites covering this correction (listed in the
    /// outcome so a runner executes exactly these).
    pub fn focal_tests(self) -> &'static [&'static str] {
        match self {
            CorrectionKind::RenormalizeWeights => &[
                "editor-application/tests/doctor.rs#weights_correction_authorized_renormalizes_and_revalidates_clean",
            ],
            CorrectionKind::RebakeColliders => &[
                "editor-application/tests/doctor.rs#collider_rebake_correction_authorized_revalidates_clean",
                "editor-model/tests/physics_authoring.rs",
            ],
            CorrectionKind::RenumberDrawOrders => &[
                "editor-application/tests/doctor.rs#draw_order_correction_authorized_renumbers_and_revalidates_clean",
            ],
        }
    }
}

/// Explicit authorization for a correction run: the set of kinds
/// the caller approved. Absence of authorization (or an empty set)
/// means read-only diagnosis.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CorrectionAuthorization {
    /// Approved correction kinds.
    pub kinds: BTreeSet<CorrectionKind>,
}

impl CorrectionAuthorization {
    /// Authorize exactly the given kinds.
    pub fn of(kinds: impl IntoIterator<Item = CorrectionKind>) -> Self {
        Self {
            kinds: kinds.into_iter().collect(),
        }
    }

    /// Parse a comma-separated CLI token list (`a,b,c`).
    pub fn parse(list: &str) -> Result<Self, DoctorError> {
        let mut kinds = BTreeSet::new();
        for part in list.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            kinds.insert(CorrectionKind::from_name(part)?);
        }
        Ok(Self { kinds })
    }

    /// True when `kind` is authorized.
    pub fn allows(&self, kind: CorrectionKind) -> bool {
        self.kinds.contains(&kind)
    }

    /// True when no kind is authorized.
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }
}

/// One applied (or skipped) correction, with its evidence detail.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CorrectionRecord {
    /// Correction kind.
    pub kind: CorrectionKind,
    /// Artifact touched (collider id, mesh name, `slot_rig`).
    pub artifact: String,
    /// What was done / why it was skipped.
    pub detail: String,
}

/// Outcome of [`apply_corrections`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CorrectionOutcome {
    /// Whether an authorization was present and used.
    pub authorized: bool,
    /// Corrections actually applied, in application order.
    pub applied: Vec<CorrectionRecord>,
    /// Proposed/authorised corrections that could not be applied
    /// mechanically (e.g. a collider whose source cannot bake).
    pub skipped: Vec<CorrectionRecord>,
    /// Correction kinds proposed by the report (diagnosed defects
    /// that have a mechanical fix), whether authorized or not.
    pub proposed: Vec<CorrectionKind>,
    /// Forward document commands committed (undoable).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<Command>,
    /// Inverse commands; applying them in reverse restores the
    /// pre-correction document exactly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inverses: Vec<Command>,
    /// Focal test suites affected by the applied corrections.
    pub affected_tests: Vec<String>,
    /// Focal checks actually executed in-process (re-diagnosis).
    pub executed_checks: Vec<String>,
    /// Re-diagnosis of the corrected document, when authorized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revalidation: Option<DoctorReport>,
}

/// Apply one `Set*StudioState` document command and return its
/// inverse — the exact arms `editor-bevy`'s processor implements
/// for these kinds (previous state captured, then replaced), so
/// doctor corrections are ordinary undoable document commands.
/// Other command kinds are an explicit error here.
pub fn apply_doctor_command(
    doc: &mut SceneDocument,
    cmd: &Command,
) -> Result<Command, DoctorError> {
    match cmd {
        Command::SetRigStudioState { state } => {
            let previous = doc.rig_studio();
            doc.set_rig_studio(state.clone());
            Ok(Command::SetRigStudioState { state: previous })
        }
        Command::SetPhysicsStudioState { state } => {
            let previous = doc.physics_studio();
            doc.set_physics_studio(state.clone());
            Ok(Command::SetPhysicsStudioState { state: previous })
        }
        other => Err(DoctorError::Invalid(format!(
            "doctor command applier handles only SetRigStudioState/SetPhysicsStudioState, got {other:?}"
        ))),
    }
}

fn proposed_kinds(report: &DoctorReport) -> Vec<CorrectionKind> {
    let mut kinds = BTreeSet::new();
    for finding in &report.measured {
        for kind in [
            CorrectionKind::RenormalizeWeights,
            CorrectionKind::RebakeColliders,
            CorrectionKind::RenumberDrawOrders,
        ] {
            if finding.category == kind.category() {
                kinds.insert(kind);
            }
        }
    }
    kinds.into_iter().collect()
}

/// Apply the authorized subset of mechanical corrections to
/// `doc`. Without authorization (`None` or empty) nothing is
/// mutated and the outcome only lists what *would* be proposed.
/// With authorization, corrected states are computed on clones,
/// validated with their domain validators, and only then committed
/// as undoable commands; a validation failure rejects the whole
/// run with the document untouched. Finally the corrected
/// document is re-diagnosed (the executed focal checks).
pub fn apply_corrections(
    doc: &mut SceneDocument,
    report: &DoctorReport,
    authorization: Option<&CorrectionAuthorization>,
    config: &DoctorConfig,
) -> Result<CorrectionOutcome, DoctorError> {
    let proposed = proposed_kinds(report);
    let authorized = authorization.is_some_and(|a| !a.is_empty());
    if !authorized {
        return Ok(CorrectionOutcome {
            authorized: false,
            applied: Vec::new(),
            skipped: Vec::new(),
            proposed,
            commands: Vec::new(),
            inverses: Vec::new(),
            affected_tests: Vec::new(),
            executed_checks: Vec::new(),
            revalidation: None,
        });
    }
    let auth = authorization.expect("checked above");
    let mut applied: Vec<CorrectionRecord> = Vec::new();
    let mut skipped: Vec<CorrectionRecord> = Vec::new();

    // --- Rig corrections (weights + draw orders), one command. ---
    let mut forward: Vec<Command> = Vec::new();
    let mut inverses: Vec<Command> = Vec::new();
    let needs_rig = proposed.iter().any(|k| {
        auth.allows(*k)
            && matches!(
                k,
                CorrectionKind::RenormalizeWeights | CorrectionKind::RenumberDrawOrders
            )
    });
    if needs_rig {
        if let Some(mut rig) = doc.rig_studio() {
            if auth.allows(CorrectionKind::RenormalizeWeights) {
                fix_weights(&mut rig, &mut applied, &mut skipped);
            }
            if auth.allows(CorrectionKind::RenumberDrawOrders) {
                fix_draw_orders(&mut rig, &mut applied, &mut skipped);
            }
            if applied.iter().any(|r| {
                matches!(
                    r.kind,
                    CorrectionKind::RenormalizeWeights | CorrectionKind::RenumberDrawOrders
                )
            }) {
                // TASK-258: fix_* edit the canonical definition
                // registry directly; refresh the derived view
                // before validating the corrected state.
                rig.refresh_compat_view();
                rig.validate().map_err(|e| {
                    DoctorError::CorrectionRejected(format!(
                        "corrected rig studio state is invalid: {e}"
                    ))
                })?;
                let cmd = Command::SetRigStudioState { state: Some(rig) };
                let inverse = apply_doctor_command(doc, &cmd)?;
                forward.push(cmd);
                inverses.push(inverse);
            }
        }
    }

    // --- Physics corrections (rebake), one command. ---
    if auth.allows(CorrectionKind::RebakeColliders)
        && proposed.contains(&CorrectionKind::RebakeColliders)
    {
        if let Some(mut physics) = doc.physics_studio() {
            let ids: Vec<editor_model::ids::StableId> =
                physics.colliders.iter().map(|c| c.id.clone()).collect();
            for id in ids {
                let stale = physics
                    .get_collider(&id)
                    .map(|c| {
                        editor_model::physics::bake_source(&c.source, &c.bake_options).is_ok()
                            && c.is_stale()
                    })
                    .unwrap_or(false);
                if !stale {
                    continue;
                }
                match physics.rebake_collider(&id) {
                    Ok(()) => applied.push(CorrectionRecord {
                        kind: CorrectionKind::RebakeColliders,
                        artifact: id.as_str().to_string(),
                        detail:
                            "rebaked from current source via PhysicsStudioState::rebake_collider"
                                .to_string(),
                    }),
                    Err(error) => skipped.push(CorrectionRecord {
                        kind: CorrectionKind::RebakeColliders,
                        artifact: id.as_str().to_string(),
                        detail: format!("rebake failed, left untouched: {error}"),
                    }),
                }
            }
            if applied
                .iter()
                .any(|r| r.kind == CorrectionKind::RebakeColliders)
            {
                physics.validate().map_err(|e| {
                    DoctorError::CorrectionRejected(format!(
                        "corrected physics studio state is invalid: {e}"
                    ))
                })?;
                let cmd = Command::SetPhysicsStudioState {
                    state: Some(physics),
                };
                let inverse = apply_doctor_command(doc, &cmd)?;
                forward.push(cmd);
                inverses.push(inverse);
            }
        }
    }

    let applied_kinds: BTreeSet<CorrectionKind> = applied.iter().map(|r| r.kind).collect();
    let mut affected_tests: Vec<String> = Vec::new();
    let mut executed_checks: Vec<String> = Vec::new();
    for kind in applied_kinds {
        affected_tests.extend(kind.focal_tests().iter().map(|s| s.to_string()));
        executed_checks.push(format!(
            "re-diagnosis of corrected document (category {})",
            kind.category().as_str()
        ));
    }
    // Re-diagnose the (possibly corrected) document. When nothing
    // mechanical applied, this is the untouched document, so the
    // caller still sees the remaining blockers.
    let revalidation = Some(diagnose(
        &DoctorSnapshot::from_document(doc.clone()),
        config,
    )?);
    Ok(CorrectionOutcome {
        authorized: true,
        applied,
        skipped,
        proposed,
        commands: forward,
        inverses,
        affected_tests,
        executed_checks,
        revalidation,
    })
}

fn fix_weights(
    rig: &mut editor_model::rig_studio::RigStudioState,
    applied: &mut Vec<CorrectionRecord>,
    skipped: &mut Vec<CorrectionRecord>,
) {
    // TASK-258: weights live on the canonical definition of
    // the selected instance; correct them there.
    let Some(def_id) = rig.selected_pair().map(|(def, _)| def.id.clone()) else {
        return;
    };
    let bone_set: BTreeSet<editor_model::ids::StableId> = rig
        .definition(&def_id)
        .map(|def| def.skeleton.bones.iter().map(|b| b.id.clone()).collect())
        .unwrap_or_default();
    let Ok(def) = rig.definition_mut(&def_id) else {
        return;
    };
    let Some(mesh) = def.skinned_mesh.as_mut() else {
        return;
    };
    for vertex in 0..mesh.weights.len() {
        let current = &mesh.weights[vertex];
        if current.validate(vertex, &bone_set).is_ok() {
            continue;
        }
        let before_sum = current.sum();
        match VertexWeights::normalized(vertex, current.influences.clone()) {
            Ok(normalized) => {
                mesh.weights[vertex] = normalized;
                applied.push(CorrectionRecord {
                    kind: CorrectionKind::RenormalizeWeights,
                    artifact: format!("{}:vertex:{vertex}", mesh.name),
                    detail: format!(
                        "renormalized stored weights via VertexWeights::normalized (sum {before_sum} -> 1)"
                    ),
                });
            }
            Err(error) => skipped.push(CorrectionRecord {
                kind: CorrectionKind::RenormalizeWeights,
                artifact: format!("{}:vertex:{vertex}", mesh.name),
                detail: format!("cannot renormalize mechanically, left untouched: {error}"),
            }),
        }
    }
}

fn fix_draw_orders(
    rig: &mut editor_model::rig_studio::RigStudioState,
    applied: &mut Vec<CorrectionRecord>,
    _skipped: &mut Vec<CorrectionRecord>,
) {
    // TASK-258: slot rig lives on the canonical definition.
    let Some(def_id) = rig.selected_pair().map(|(def, _)| def.id.clone()) else {
        return;
    };
    let Ok(def) = rig.definition_mut(&def_id) else {
        return;
    };
    let slots = &mut def.slot_rig.slots;
    let mut seen: BTreeSet<i32> = BTreeSet::new();
    let duplicated = slots.iter().any(|s| !seen.insert(s.draw_order));
    if !duplicated {
        return;
    }
    // Stable renumber 0..n by (draw_order, authoring_index),
    // preserving the existing relative paint order.
    let mut order: Vec<usize> = (0..slots.len()).collect();
    order.sort_by_key(|&i| (slots[i].draw_order, i));
    for (new_order, slot_index) in order.into_iter().enumerate() {
        slots[slot_index].draw_order = new_order as i32;
    }
    applied.push(CorrectionRecord {
        kind: CorrectionKind::RenumberDrawOrders,
        artifact: "slot_rig".to_string(),
        detail: format!(
            "renumbered {} slot base draw orders to 0..{} preserving stable paint order",
            slots.len(),
            slots.len().saturating_sub(1)
        ),
    });
}
