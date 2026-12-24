//! Native motion-clip generator (TASK-265 typed composition).
//!
//! The movement step of the LEGO chain `geometry/rig →
//! studio → movement`: consumes a referenced
//! `rig-studio-state` artifact (a serialized
//! [`RigStudioState`] — from [`super::rig_templates`]'s
//! bundle consumer or a `gen.character.*` blueprint),
//! builds the model [`MotionGenerator`] over that state's
//! skeleton + joint limits (TASK-217), bakes the requested
//! motion (`idle` / `walk` / `run` / `jump`) to a
//! [`BoneClip`] at the declared fps and returns the clip as
//! the candidate bytes (output kind `bone-clip`).
//!
//! This is a consumer of existing model machinery only: no
//! new motion math, registry or runtime. Generation writes
//! nothing; publication stays the C02/ChangeSet paths. The
//! composition layer checks the referenced artifact's
//! kind/hash before execution; the kind check here is the
//! second line for direct callers. Class choice (declared):
//! **native only**, like the rig family — a baked clip
//! exceeds the sandbox envelope budget.

use std::sync::Arc;

use editor_model::rig_motion::{GaitParams, IdleParams, JumpParams, MotionGenerator, Terrain};
use editor_model::rig_studio::RigStudioState;
use serde_json::Value;

use super::{
    CancellationToken, GeneratorError, GeneratorInput, GeneratorRegistry, NativeGenerator,
};

/// Native dispatch key of the motion-clip consumer
/// (`gen.motion.clip`, TASK-265).
pub const MOTION_CLIP_ENTRY: &str = "rig_motion_clip";

/// The typed input artifact kind this consumer requires.
pub const RIG_STUDIO_STATE_KIND: &str = "rig-studio-state";

fn failed(message: impl Into<String>) -> GeneratorError {
    GeneratorError::GeneratorFailed(message.into())
}

/// The native implementor behind [`MOTION_CLIP_ENTRY`].
#[derive(Debug, Clone, Copy, Default)]
pub struct MotionClipGenerator;

impl NativeGenerator for MotionClipGenerator {
    fn generate(
        &self,
        input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        token.check(&input.generator_id)?;
        let artifact = input.inputs.first().ok_or_else(|| {
            failed(format!(
                "motion clip requires one typed input artifact of kind '{RIG_STUDIO_STATE_KIND}'"
            ))
        })?;
        if artifact.artifact_ref.kind != RIG_STUDIO_STATE_KIND {
            return Err(failed(format!(
                "motion clip consumed a '{}' artifact; expected '{RIG_STUDIO_STATE_KIND}' from step '{}'",
                artifact.artifact_ref.kind, artifact.artifact_ref.step_id
            )));
        }
        let state: RigStudioState = serde_json::from_slice(&artifact.bytes)
            .map_err(|e| failed(format!("motion clip input is not a rig studio state: {e}")))?;
        state
            .validate()
            .map_err(|e| failed(format!("rig studio state: {e}")))?;
        let params = &input.parameters;
        let motion = params
            .get("motion")
            .and_then(Value::as_str)
            .unwrap_or("idle");
        let fps = params
            .get("fps")
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(12.0);
        let amplitude = params
            .get("amplitude")
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(1.0);
        let limits = Some(&state.joint_limits);
        let generator = match motion {
            "idle" => MotionGenerator::idle(
                &state.skeleton,
                limits,
                IdleParams {
                    amplitude,
                    ..IdleParams::default()
                },
            ),
            "walk" => MotionGenerator::walk(
                &state.skeleton,
                limits,
                GaitParams::default(),
                Terrain::flat(0.0),
            ),
            "run" => MotionGenerator::run(
                &state.skeleton,
                limits,
                GaitParams::default(),
                Terrain::flat(0.0),
            ),
            "jump" => MotionGenerator::jump(
                &state.skeleton,
                limits,
                JumpParams::default(),
                Terrain::flat(0.0),
            ),
            other => {
                return Err(failed(format!(
                    "unknown motion '{other}': expected idle, walk, run or jump"
                )));
            }
        }
        .map_err(|e| failed(format!("motion '{motion}': {e}")))?;
        let clip = generator
            .bake(motion.to_string(), fps)
            .map_err(|e| failed(format!("motion '{motion}' bake: {e}")))?;
        token.check(&input.generator_id)?;
        serde_json::to_vec(&clip).map_err(|e| failed(e.to_string()))
    }
}

/// Register the motion-clip consumer by dispatch key. Called
/// by [`GeneratorRegistry::with_builtins`]; installing the
/// `gen.motion.clip` manifest without this registration is
/// rejected at install time by the native-entry gate.
pub fn register_motion_clip_generator(registry: &mut GeneratorRegistry) {
    registry.register_native(MOTION_CLIP_ENTRY, Arc::new(MotionClipGenerator));
}
