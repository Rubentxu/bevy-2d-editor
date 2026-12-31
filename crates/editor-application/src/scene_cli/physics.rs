//! Physics studio commands (TASK-772). The agent lane reads and
//! writes the same `PhysicsStudioState` the Colisiones GUI commits
//! through `Command::SetPhysicsStudioState` (TASK-223): `physics-set`
//! runs the identical `PhysicsStudioState::validate` gate the
//! document processor applies, and `physics-move-vertex` runs the
//! identical atomic model operation as the studio drag
//! (`PhysicsStudioState::move_collider_vertex`, edit + rebake as one
//! op). Coordinates are model y-up source units — the single
//! display-space conversion belongs to the GUI boundary, never here
//! (TASK-772 AC2: Y converts only once, at trace/display time).
//! Body simulation is out of scope (TASK-772 AC3): colliders are
//! baked polygons plus material/filter/role, nothing integrates.

use clap::Subcommand;
use editor_model::document::Vec2;
use editor_model::ids::StableId;
use editor_model::physics::{PhysicsError, PhysicsStudioState};
use serde_json::{Value, json};
use std::path::PathBuf;

use crate::scene_service::SceneInfo;

use super::{CliError, Outcome, authoring_service, invalid_input, scene_envelope};

#[derive(Debug, Subcommand)]
pub(super) enum PhysicsCommand {
    /// Print the physics studio state of a scene (TASK-772): the
    /// full state plus, per collider, its bake hash, staleness and
    /// baked geometry — the fields the GUI/CLI parity contrast
    /// compares on the same revision.
    #[command(name = "physics-get")]
    Get {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
    },
    /// Replace (or with `--clear`, remove) the physics studio state
    /// — the CLI twin of `SetPhysicsStudioState`. The state passes
    /// the same validation gate as the document processor; an
    /// invalid state is refused (exit 5) and the scene is left
    /// untouched. `--state` takes the `PhysicsStudioState` JSON.
    #[command(name = "physics-set")]
    Set {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene.
        #[arg(long)]
        path: String,
        /// `PhysicsStudioState` JSON to store.
        #[arg(long)]
        state: Option<String>,
        /// Remove the stored physics studio state instead.
        #[arg(long)]
        clear: bool,
        /// Expected current scene revision (SHA-256 hex from `open`).
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Move one collider source vertex and rebake atomically
    /// (TASK-772) — the CLI twin of the Colisiones drag gesture.
    /// Coordinates are model y-up source units. A shape that no
    /// longer bakes is refused with the vertex named and the scene
    /// left byte-for-byte intact.
    #[command(name = "physics-move-vertex")]
    MoveVertex {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene.
        #[arg(long)]
        path: String,
        /// Collider stable id in the physics studio state.
        #[arg(long)]
        collider: String,
        /// Source contour index (0-based).
        #[arg(long)]
        contour: usize,
        /// Vertex index within the contour (0-based).
        #[arg(long)]
        vertex: usize,
        /// New vertex X (model y-up source units).
        #[arg(long, allow_negative_numbers = true)]
        x: f32,
        /// New vertex Y (model y-up source units).
        #[arg(long, allow_negative_numbers = true)]
        y: f32,
        /// Expected current scene revision (SHA-256 hex from `open`).
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Simplify one collider contour at `--tolerance` and recalculate
    /// its baked geometry atomically (TASK-800) — the headless twin
    /// of the Colisiones studio simplify+regenerate gestures: one
    /// domain request (`PhysicsStudioState::simplify_and_rebake`)
    /// plus one `physics-get` read verify the same convex pieces,
    /// footprint and bake hash. Refusals (invalid tolerance,
    /// parametric source, collapsing simplification, unknown
    /// collider, stale revision) write nothing.
    #[command(name = "physics-simplify-rebake")]
    SimplifyRebake {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene.
        #[arg(long)]
        path: String,
        /// Collider stable id in the physics studio state.
        #[arg(long)]
        collider: String,
        /// Douglas-Peucker tolerance in model source units (>= 0).
        #[arg(long, allow_negative_numbers = true)]
        tolerance: f32,
        /// Expected current scene revision (SHA-256 hex from `open`).
        #[arg(long)]
        expected_revision: Option<String>,
    },
}

impl PhysicsCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            PhysicsCommand::Get { .. } => "physics-get",
            PhysicsCommand::Set { .. } => "physics-set",
            PhysicsCommand::MoveVertex { .. } => "physics-move-vertex",
            PhysicsCommand::SimplifyRebake { .. } => "physics-simplify-rebake",
        }
    }
}

/// Per-collider summary shared by every physics envelope: identity,
/// role, bake hash, staleness and the baked geometry itself — the
/// exact fields AC2 contrasts between the GUI command and this lane.
fn collider_summaries(state: &PhysicsStudioState) -> Value {
    json!(state
        .colliders
        .iter()
        .map(|c| json!({
            "id": c.id.as_str(),
            "owner_entity": c.owner_entity.as_ref().map(|o| o.as_str()),
            "role": c.role,
            "bake_hash": c.bake_hash,
            "is_stale": c.is_stale(),
            "area": c.area(),
            "baked_polygons": c.baked_polygons,
        }))
        .collect::<Vec<_>>())
}

fn physics_envelope(
    info: &SceneInfo,
    command: &str,
    state: Option<&PhysicsStudioState>,
) -> Value {
    scene_envelope(
        info,
        command,
        json!({
            "state": state,
            "colliders": state.map(collider_summaries).unwrap_or_else(|| json!([])),
        }),
    )
}

#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
pub(super) fn run_physics_command(command: PhysicsCommand) -> Result<Outcome, CliError> {
    match command {
        PhysicsCommand::Get { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let (info, doc) = service.open(&path)?;
            let state = doc.physics_studio();
            Ok(Outcome::Json(physics_envelope(
                &info,
                "physics-get",
                state.as_ref(),
            )))
        }
        PhysicsCommand::Set {
            project_dir,
            path,
            state: raw_state,
            clear,
            expected_revision,
        } => {
            if clear && raw_state.is_some() {
                return Err(invalid_input(
                    "--state and --clear are mutually exclusive".to_string(),
                ));
            }
            let next: Option<PhysicsStudioState> = match (raw_state, clear) {
                (Some(raw), false) => {
                    let parsed: PhysicsStudioState = serde_json::from_str(&raw).map_err(|e| {
                        invalid_input(format!("--state is not a PhysicsStudioState: {e}"))
                    })?;
                    // The same gate the document processor applies to
                    // SetPhysicsStudioState (TASK-223/772).
                    parsed.validate().map_err(|e| {
                        invalid_input(format!("invalid physics studio state: {e}"))
                    })?;
                    Some(parsed)
                }
                (None, true) => None,
                (None, false) => {
                    return Err(invalid_input(
                        "one of --state or --clear is required".to_string(),
                    ));
                }
                (Some(_), true) => unreachable!("rejected above"),
            };
            let service = authoring_service(&project_dir)?;
            let (_info, mut doc) = service.open(&path)?;
            doc.set_physics_studio(next.clone());
            let info = service.save(&path, &doc, expected_revision.as_deref())?;
            Ok(Outcome::Json(physics_envelope(
                &info,
                "physics-set",
                next.as_ref(),
            )))
        }
        PhysicsCommand::MoveVertex {
            project_dir,
            path,
            collider,
            contour,
            vertex,
            x,
            y,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (_info, mut doc) = service.open(&path)?;
            let Some(mut state) = doc.physics_studio() else {
                return Err(invalid_input(format!(
                    "scene {path} has no physics studio state; trace or set one first"
                )));
            };
            let id = StableId::new(&collider);
            state
                .move_collider_vertex(&id, contour, vertex, Vec2::new(x, y))
                .map_err(|e| match e {
                    PhysicsError::UnknownCollider(_) => CliError::Semantic(
                        crate::scene_service::SemanticError::NotFound(collider.clone()),
                    ),
                    other => invalid_input(other.to_string()),
                })?;
            doc.set_physics_studio(Some(state.clone()));
            let info = service.save(&path, &doc, expected_revision.as_deref())?;
            Ok(Outcome::Json(physics_envelope(
                &info,
                "physics-move-vertex",
                Some(&state),
            )))
        }
        PhysicsCommand::SimplifyRebake {
            project_dir,
            path,
            collider,
            tolerance,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (_info, mut doc) = service.open(&path)?;
            let Some(mut state) = doc.physics_studio() else {
                return Err(invalid_input(format!(
                    "scene {path} has no physics studio state; trace or set one first"
                )));
            };
            let id = StableId::new(&collider);
            let footprint = state
                .simplify_and_rebake(&id, tolerance)
                .map_err(|e| match e {
                    PhysicsError::UnknownCollider(_) => CliError::Semantic(
                        crate::scene_service::SemanticError::NotFound(collider.clone()),
                    ),
                    other => invalid_input(other.to_string()),
                })?;
            doc.set_physics_studio(Some(state.clone()));
            let info = service.save(&path, &doc, expected_revision.as_deref())?;
            let mut envelope = physics_envelope(&info, "physics-simplify-rebake", Some(&state));
            envelope["footprint"] = serde_json::to_value(&footprint).expect("footprint serializes");
            Ok(Outcome::Json(envelope))
        }
    }
}
