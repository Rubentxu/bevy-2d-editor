//! Native rig-template generators (TASK-216, composable-studio C10)
//! over the C09 generator registry.
//!
//! Each of the nine anatomical templates
//! ([`editor_model::rig_templates`]) installs as one native-class
//! C09 generator (`gen.rig.<slug>`, dispatch key `rig_<slug>`)
//! through the shipped manifests in `kits/generators/rig-*/`.
//! Execution runs the pure model generator and returns the
//! serialized [`RigTemplateBundle`] as the candidate bytes;
//! publication is C02's atomic path via `execute_and_publish`
//! (unchanged from C09) — this module adds no new registry,
//! tracker or runtime, and generation itself writes nothing.
//!
//! Parameter flow is two-layered, by design: the manifest schema
//! (integers with min/max/default per template) rejects
//! out-of-range input before execution with
//! [`GeneratorError::InvalidParameter`]; the model re-validates
//! (`validate_params`) so direct in-process callers get the same
//! typed rejection, surfaced here as
//! [`GeneratorError::GeneratorFailed`] carrying the model error.
//! Cross-field rules the schema subset cannot express (vegetation
//! branch pairs vs trunk levels) only the model layer can judge.
//!
//! Class choice (declared): **native only**. A bundle exceeds the
//! ~1900-byte sandbox transport cap of the Code Mode envelope even
//! for the smallest template, so a JS sandbox twin cannot carry
//! the candidate today; see the model module docs. Discovery
//! parity (SDK/MCP/CLI `generator-list`/`generator-describe`,
//! Code Mode allowlist) is inherited from C09; GUI/DSL/WebMCP are
//! NOT_RUN (C12 Rig Studio).

use std::sync::Arc;

use editor_model::rig_templates::{
    RigTemplateBundle, RigTemplateKind, RigTemplateParams, generate_rig_template,
};
use serde_json::Value;

use super::{
    CancellationToken, GeneratorError, GeneratorInput, GeneratorRegistry, NativeGenerator,
};

/// Read an integer parameter with a fallback default; negative or
/// non-integer values (only reachable by direct callers bypassing
/// schema validation) fall back too — the model range checks then
/// judge the effective value.
fn param_i64(params: &Value, key: &str, default: i64) -> i64 {
    params
        .get(key)
        .and_then(Value::as_i64)
        .filter(|v| *v >= 0)
        .unwrap_or(default)
}

/// Extract effective template parameters from a generator parameter
/// object (schema defaults already applied on the registry path;
/// per-template model defaults otherwise).
pub fn parse_rig_template_params(kind: RigTemplateKind, parameters: &Value) -> RigTemplateParams {
    let defaults = kind.default_params();
    let size = parameters
        .get("size")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
        .unwrap_or(defaults.size);
    RigTemplateParams {
        size,
        segments: param_i64(parameters, "segments", defaults.segments as i64) as u32,
        limb_pairs: param_i64(parameters, "limb_pairs", defaults.limb_pairs as i64) as u32,
        limb_segments: param_i64(parameters, "limb_segments", defaults.limb_segments as i64) as u32,
    }
}

/// The native implementor behind every `rig_<slug>` dispatch key.
/// One struct parameterized by template kind; the seed reaches the
/// model generator unchanged (only vegetation consumes it).
#[derive(Debug, Clone, Copy)]
pub struct RigTemplateGenerator {
    /// Template this implementor builds.
    pub kind: RigTemplateKind,
}

impl NativeGenerator for RigTemplateGenerator {
    fn generate(
        &self,
        input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        token.check(&input.generator_id)?;
        let params = parse_rig_template_params(self.kind, &input.parameters);
        let bundle: RigTemplateBundle = generate_rig_template(self.kind, &params, input.seed)
            .map_err(|e| {
                GeneratorError::GeneratorFailed(format!("rig template '{}': {e}", self.kind.slug()))
            })?;
        token.check(&input.generator_id)?;
        serde_json::to_vec(&bundle).map_err(|e| GeneratorError::GeneratorFailed(e.to_string()))
    }
}

/// Register all nine rig-template implementors by dispatch key.
/// Called by [`GeneratorRegistry::with_builtins`]; installing a
/// `gen.rig.*` manifest without this registration is rejected at
/// install time by the C09 native-entry gate, as designed.
pub fn register_rig_template_generators(registry: &mut GeneratorRegistry) {
    for kind in RigTemplateKind::all() {
        registry.register_native(
            &kind.native_entry(),
            Arc::new(RigTemplateGenerator { kind }),
        );
    }
}
