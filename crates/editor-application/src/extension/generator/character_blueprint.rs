//! Native character-blueprint generators (TASK-219 C13 biped;
//! TASK-241 creature) over the C09 generator registry.
//!
//! The shipped `kits/generators/character-biped/` manifest
//! (`gen.character.biped`, dispatch key `character_biped`) and
//! its `character-creature/` sibling (`gen.character.creature`,
//! quadruped template, dispatch key `character_creature`) run
//! the pure model generator
//! ([`editor_model::character_blueprint`]) and returns the
//! serialized [`RigStudioState`](editor_model::RigStudioState) as
//! the candidate bytes; publication is C02's atomic path via
//! `execute_and_publish` (unchanged from C09) — this module adds
//! no registry, tracker or runtime, and generation writes
//! nothing.
//!
//! Parameter flow mirrors C10's two layers: the manifest schema
//! (integers with min/max/default) rejects out-of-range input
//! before execution, and the model re-validates (seed mandatory,
//! template biped-only, build/palette ranges), surfaced here as
//! [`GeneratorError::GeneratorFailed`]. The mandatory C09 seed
//! drives palette + garment selection, so the manifest declares
//! `seed_sensitive: true`.
//!
//! Class choice (declared): **native only**. A full blueprint
//! state (appearance meshes + baked clips) far exceeds the
//! declared budget, so no JS twin is shipped that can carry the
//! candidate today. Discovery parity (SDK/MCP/CLI
//! `generator-list`/`generator-describe`, Code Mode allowlist) is
//! inherited from C09; GUI/DSL/WebMCP are NOT_RUN (the C12 Rig
//! Studio already opens the generated state; no new panel).

use std::sync::Arc;

use editor_model::character_blueprint::{
    CHARACTER_NATIVE_ENTRY, CREATURE_NATIVE_ENTRY, CharacterBlueprintParams,
    generate_character_blueprint,
};
use editor_model::rig_templates::RigTemplateKind;
use serde_json::Value;

use super::rig_templates::parse_rig_template_params;
use super::{
    CancellationToken, GeneratorError, GeneratorInput, GeneratorRegistry, NativeGenerator,
};

/// The native implementor behind the `character_biped` key.
#[derive(Debug, Clone, Copy, Default)]
pub struct CharacterBlueprintGenerator;

impl NativeGenerator for CharacterBlueprintGenerator {
    fn generate(
        &self,
        input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        token.check(&input.generator_id)?;
        let rig_params = parse_rig_template_params(RigTemplateKind::Biped, &input.parameters);
        let params = CharacterBlueprintParams {
            rig_params,
            seed: Some(input.seed),
            ..CharacterBlueprintParams::default()
        };
        let outcome = generate_character_blueprint(&params)
            .map_err(|e| GeneratorError::GeneratorFailed(format!("character blueprint: {e}")))?;
        token.check(&input.generator_id)?;
        serde_json::to_vec(&outcome.state)
            .map_err(|e| GeneratorError::GeneratorFailed(e.to_string()))
    }
}

/// The native implementor behind the `character_creature` key
/// (TASK-241): identical candidate contract to the biped (a
/// serialized `RigStudioState`; the composed physics colliders
/// are a model-API outcome surface, applied through the existing
/// Physics Studio store — see `editor_model::character_blueprint`).
#[derive(Debug, Clone, Copy, Default)]
pub struct CreatureBlueprintGenerator;

impl NativeGenerator for CreatureBlueprintGenerator {
    fn generate(
        &self,
        input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        token.check(&input.generator_id)?;
        let mut params = CharacterBlueprintParams::creature(input.seed);
        params.rig_params =
            parse_rig_template_params(RigTemplateKind::Quadruped, &input.parameters);
        let outcome = generate_character_blueprint(&params)
            .map_err(|e| GeneratorError::GeneratorFailed(format!("creature blueprint: {e}")))?;
        token.check(&input.generator_id)?;
        serde_json::to_vec(&outcome.state)
            .map_err(|e| GeneratorError::GeneratorFailed(e.to_string()))
    }
}

/// Register the character-blueprint implementors by dispatch key.
/// Called by [`GeneratorRegistry::with_builtins`]; installing a
/// `gen.character.biped`/`gen.character.creature` manifest without
/// its registration is rejected at install time by the C09
/// native-entry gate.
pub fn register_character_blueprint_generator(registry: &mut GeneratorRegistry) {
    registry.register_native(
        CHARACTER_NATIVE_ENTRY,
        Arc::new(CharacterBlueprintGenerator),
    );
    registry.register_native(CREATURE_NATIVE_ENTRY, Arc::new(CreatureBlueprintGenerator));
}

/// Effective blueprint parameters for a generator parameter object
/// (schema defaults already applied on the registry path). Kept
/// for SDK callers that probe the parameter flow; execution uses
/// the same parse. `seed` is the mandatory C09 input seed.
pub fn parse_character_blueprint_params(seed: u64, parameters: &Value) -> CharacterBlueprintParams {
    CharacterBlueprintParams {
        rig_params: parse_rig_template_params(RigTemplateKind::Biped, parameters),
        seed: Some(seed),
        ..CharacterBlueprintParams::default()
    }
}

/// Effective creature-blueprint parameters for a generator
/// parameter object (schema defaults already applied on the
/// registry path). `seed` is the mandatory C09 input seed.
pub fn parse_creature_blueprint_params(seed: u64, parameters: &Value) -> CharacterBlueprintParams {
    let mut params = CharacterBlueprintParams::creature(seed);
    params.rig_params = parse_rig_template_params(RigTemplateKind::Quadruped, parameters);
    params
}
