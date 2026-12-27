//! TASK-622 (KIT-03 R22): editable level blueprint — hero, three
//! seeds and exit — derived by composing the shipped recipes,
//! with no parallel generator and no core changes.
//!
//! ## Slots (the parametrized blueprint)
//!
//! | Slot | Recipe reused | What it pins |
//! |---|---|---|
//! | `heroe` | Character Blueprint (`generado.character.biped`, TASK-219/241) | rig template params, palette/build, manual appearance adjustments |
//! | `arte` | Atlas packer (TASK-220) + World Studio tileset | atlas frame ids, tileset id |
//! | `recorrido` | Platformer fragment generator (TASK-215) + World Studio (TASK-225) | ground/platforms/enemy layout, procedural tile world, hand-painted cells |
//! | `objetivo` | Gameplay Lab (TASK-229) | resource `semilla` ×3, exit door cost, player/seed spawns |
//!
//! The scene itself is authored through the TASK-620
//! `SceneService` surface (unchanged), and the seed/hazard/exit
//! entities follow the runtime's shipped naming rules
//! (`Pickup`/`Hazard*`/`Goal`, TASK-203) that
//! `gameplay-runtime` markers derive from — the same entities
//! `play-scene` plays.
//!
//! ## Manual adjustments survive regeneration (AC1)
//!
//! Declared policy, mirroring World Studio's override rule at
//! blueprint granularity: a fresh generation from the seed is
//! the base; every adjustment *registered in the blueprint*
//! (hero slot substitutions/tints, active skin/clip, world cell
//! paints, hero jump velocity) is reapplied on top before
//! validation. Adjustments made only in session memory and
//! never registered are lost on regeneration — exactly the
//! pre-blueprint behaviour the AC1 test pins as the negative
//! case. Rig identity (bone ids/hierarchy/FK) comes from the
//! seed-independent template, so appearance changes never move
//! the rig.

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;

use editor_application::extension::generator::platformer::build_fragment;
use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::atlas::{AtlasPlan, AtlasSource, PackOptions, pack_atlas};
use editor_model::character_blueprint::{
    CharacterBlueprintOutcome, CharacterBlueprintParams, generate_character_blueprint,
    substitute_slot_attachment,
};
use editor_model::component::ComponentInstance;
use editor_model::document::Color;
use editor_model::gameplay_lab::{LabBehaviorSpec, LabRecipeState, LabScenario};
use editor_model::ids::StableId;
use editor_model::principal::Principal;
use editor_model::rig_templates::RigTemplateKind;
use editor_model::schema::ComponentTypeId;
use editor_model::time::Timestamp;
use editor_model::world_studio::{
    GeneratedWorld, WorldGenParams, WorldStudioState, regenerate_from_state,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Extension-data key the blueprint record persists under.
pub const BLUEPRINT_KEY: &str = "nivel622_blueprint";
/// Fragment version pinned by the recorrido slot (TASK-621 golden).
pub const NIVEL_FRAGMENT_VERSION: &str = "1.0.0";
/// Seed entity ids (names are `Pickup` per the runtime rule).
pub const SEMILLA_IDS: [&str; 3] = ["semilla_0", "semilla_1", "semilla_2"];
/// Resource credited by every seed (Gameplay Lab slot).
pub const RECURSO_SEMILLA: &str = "semilla";
/// Hero entity id in the created scene.
pub const HERO_ID: &str = "hero";
/// Exit entity id (`Goal`-named for the runtime marker rule).
pub const SALIDA_ID: &str = "salida";
/// Hazard entity id (`Hazard`-named for the runtime marker rule).
pub const HAZARD_ID: &str = "hazard";

const HERO_START_X: f64 = -320.0;
const SEMILLA_XS: [f64; 3] = [-160.0, 0.0, 160.0];
const HAZARD_X: f64 = 240.0;
const SALIDA_X: f64 = 380.0;
const WORLD_WIDTH: u32 = 20;
const WORLD_HEIGHT: u32 = 12;

fn step(name: &str, error: SemanticError) -> String {
    format!("{name}: {} ({})", error.message(), error.code())
}

fn check(condition: bool, message: String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message) }
}

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

/// One manual hero-appearance adjustment registered in the
/// blueprint: show `attachment` (or hide the slot with `None`)
/// in `slot`, optionally with a wholesale tint override.
/// Reapplied after every regeneration (see module docs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SustitucionManual {
    /// Slot id (e.g. `slot_accessory`, `slot_headwear`).
    pub slot: String,
    /// Attachment id to show, `None` hides the slot.
    pub attachment: Option<String>,
    /// Tint override `[r, g, b, a]` (sRGB floats), when authored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<[f32; 4]>,
}

/// Hero slot: Character Blueprint parameters plus the manual
/// appearance adjustments that regeneration must preserve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeroeSlot {
    /// Piece-width multiplier (0.5..=2.0; bones never move).
    pub build: f32,
    /// Manual palette override; `None` lets the seed pick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette_override: Option<usize>,
    /// Manual slot substitutions (rig-safe appearance swaps).
    #[serde(default)]
    pub sustituciones_manuales: Vec<SustitucionManual>,
    /// Manual active skin; `None` keeps the seeded skin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_activa_manual: Option<String>,
    /// Manual active clip; `None` keeps the generated `walk`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip_activo_manual: Option<String>,
}

/// Arte slot: atlas frames the level art resolves through and
/// the World Studio tileset the tilemap derives against.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArteSlot {
    /// Tileset id stamped on the derived Wang tile layer.
    pub tileset_id: String,
    /// Atlas frame ids (`hero_frame`, `semilla_frame`, tiles…).
    pub frames: Vec<String>,
}

/// Recorrido slot: platformer-fragment layout parameters plus
/// the World Studio state (generation params + hand-painted
/// cell overrides) and the manual hero jump velocity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecorridoSlot {
    /// Floating platform count (fragment generator parameter).
    pub platform_count: i64,
    /// Level width in world units (fragment generator parameter).
    pub level_width: i64,
    /// Enemy patrol speed (0 freezes the enemy; this level's
    /// routes walk/jump at ground level under its patrol lane).
    pub enemy_speed: i64,
    /// World Studio state: regenerating it preserves every
    /// painted override (TASK-225 declared policy).
    pub world_state: WorldStudioState,
    /// Manual `game.PlatformProfile.jump_velocity` (world
    /// units/s) applied to the hero; `None` = shared default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero_jump_velocity_manual: Option<f64>,
}

/// Objetivo slot: the win condition as Gameplay Lab parameters —
/// collect `total_semillas` of resource `recurso` to open the
/// exit door, then touch the exit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjetivoSlot {
    /// Resource credited by each seed.
    pub recurso: String,
    /// Confirmed seeds the exit requires (3 for this level).
    pub total_semillas: usize,
    /// Exit entity id (`salida`, `Goal`-named in the scene).
    pub entidad_salida: String,
}

/// The parametrized level blueprint (KIT-03): one seed drives
/// every slot's generation; manual adjustments live in the
/// slots and survive regeneration with the same seed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NivelBlueprint {
    /// Mandatory generation seed for every slot.
    pub seed: u64,
    /// Hero slot (Character Blueprint recipe).
    pub heroe: HeroeSlot,
    /// Arte slot (atlas + tileset references).
    pub arte: ArteSlot,
    /// Recorrido slot (fragment + World Studio recipes).
    pub recorrido: RecorridoSlot,
    /// Objetivo slot (Gameplay Lab recipe).
    pub objetivo: ObjetivoSlot,
}

impl NivelBlueprint {
    /// Blueprint with the KIT-03 defaults for `seed`: biped hero
    /// (seeded palette, build 1.0, no manual adjustments), the
    /// shipped atlas/tileset references, 2 floating platforms
    /// over an 800-unit ground with a frozen patrol enemy, a
    /// 20×12 procedural world, and the 3-seed exit objective.
    pub fn nuevo(seed: u64) -> Self {
        let mut world_state = WorldStudioState::default();
        world_state.params = Some(WorldGenParams::new(seed, WORLD_WIDTH, WORLD_HEIGHT));
        Self {
            seed,
            heroe: HeroeSlot {
                build: 1.0,
                palette_override: None,
                sustituciones_manuales: Vec::new(),
                skin_activa_manual: None,
                clip_activo_manual: None,
            },
            arte: ArteSlot {
                tileset_id: "world_tileset".to_string(),
                frames: vec![
                    "hero_frame".to_string(),
                    "semilla_frame".to_string(),
                    "tile_grass".to_string(),
                    "tile_dirt".to_string(),
                    "tile_stone".to_string(),
                ],
            },
            recorrido: RecorridoSlot {
                platform_count: 2,
                level_width: 800,
                enemy_speed: 0,
                world_state,
                hero_jump_velocity_manual: None,
            },
            objetivo: ObjetivoSlot {
                recurso: RECURSO_SEMILLA.to_string(),
                total_semillas: SEMILLA_IDS.len(),
                entidad_salida: SALIDA_ID.to_string(),
            },
        }
    }

    /// Register a manual hero-appearance adjustment (AC1):
    /// on every regeneration the slot shows `attachment`
    /// (`None` hides it) with the optional wholesale `tint`
    /// `[r, g, b, a]`, whatever the seed chose. Registering the
    /// same slot again replaces its previous adjustment.
    pub fn registrar_sustitucion_manual(
        &mut self,
        slot: &str,
        attachment: Option<&str>,
        tint: Option<[f32; 4]>,
    ) {
        let manual = SustitucionManual {
            slot: slot.to_string(),
            attachment: attachment.map(str::to_string),
            tint,
        };
        match self
            .heroe
            .sustituciones_manuales
            .iter_mut()
            .find(|m| m.slot == slot)
        {
            Some(existing) => *existing = manual,
            None => self.heroe.sustituciones_manuales.push(manual),
        }
    }

    /// Register a manual world-cell paint through World
    /// Studio's typed override path (provenance included).
    /// Out-of-grid cells and undeclared biomes fail loud.
    pub fn pintar_celda_manual(
        &mut self,
        cell: (i32, i32),
        value: i32,
        reason: &str,
    ) -> Result<(), String> {
        self.recorrido
            .world_state
            .paint_override(cell, value, Principal::User, Timestamp(1), reason)
            .map_err(|e| format!("paint manual cell {cell:?}: {e}"))
    }

    /// Content fingerprint of this blueprint record (canonical
    /// JSON revision, same rule the store revisions use).
    pub fn fingerprint(&self) -> String {
        let bytes = serde_json::to_vec(self).unwrap_or_else(|_| Vec::new());
        editor_model::revision::revision_of_bytes(&bytes)
    }

    /// Generate every slot from the blueprint seed and reapply
    /// the registered manual adjustments (AC1 policy). Pure:
    /// same blueprint ⇒ identical generation, nothing written.
    pub fn generar(&self) -> Result<NivelGenerado, String> {
        let heroe = self.generar_heroe()?;
        let mundo = regenerate_from_state(&self.recorrido.world_state)
            .map_err(|e| format!("world regeneration: {e}"))?;
        let fragmento = build_fragment(
            self.seed,
            NIVEL_FRAGMENT_VERSION,
            &json!({
                "platform_count": self.recorrido.platform_count,
                "pickup_count": 0,
                "level_width": self.recorrido.level_width,
                "enemy_speed": self.recorrido.enemy_speed,
            }),
        );
        let ground_top = ground_top_of(&fragmento)?;
        let atlas = self.pack_atlas()?;
        let lab = self.escenario_lab(ground_top);
        let mut lab_state = LabRecipeState::new();
        let published = lab_state
            .publish(lab.clone())
            .map_err(|e| format!("lab publish: {e}"))?;
        Ok(NivelGenerado {
            heroe,
            mundo,
            fragmento,
            lab,
            lab_fingerprint: published.fingerprint,
            atlas,
            ground_top,
        })
    }

    /// Hero slot generation: fresh Character Blueprint for the
    /// seed, then manual skin/clip selection and substitutions
    /// reapplied in that order (substitutions land on the
    /// manually selected skin, not the seeded one).
    fn generar_heroe(&self) -> Result<CharacterBlueprintOutcome, String> {
        let mut params = CharacterBlueprintParams::biped(self.seed);
        params.template = RigTemplateKind::Biped;
        params.build = self.heroe.build;
        params.palette = self.heroe.palette_override;
        let mut outcome = generate_character_blueprint(&params)
            .map_err(|e| format!("hero blueprint generation: {e}"))?;
        let state = &mut outcome.state;
        if let Some(skin) = &self.heroe.skin_activa_manual {
            state
                .set_active_skin(&sid(skin))
                .map_err(|e| format!("manual active skin '{skin}': {e}"))?;
        }
        for manual in &self.heroe.sustituciones_manuales {
            substitute_slot_attachment(
                state,
                &sid(&manual.slot),
                manual.attachment.as_deref().map(sid),
            )
            .map_err(|e| format!("manual substitution {}: {e}", manual.slot))?;
            if let Some(tint) = manual.tint {
                self.apply_manual_tint(state, manual, tint)?;
            }
        }
        if let Some(clip) = &self.heroe.clip_activo_manual {
            state
                .set_active_clip(Some(clip))
                .map_err(|e| format!("manual active clip '{clip}': {e}"))?;
        }
        state
            .validate()
            .map_err(|e| format!("hero rig validation: {e}"))?;
        Ok(outcome)
    }

    /// Apply one manual tint override on the active skin entry
    /// (attachment/draw order already on the entry are kept),
    /// then refresh the compatibility view and revalidate.
    fn apply_manual_tint(
        &self,
        state: &mut editor_model::rig_studio::RigStudioState,
        manual: &SustitucionManual,
        tint: [f32; 4],
    ) -> Result<(), String> {
        let (def_id, active_skin) = state
            .selected_pair()
            .map(|(def, inst)| (def.id.clone(), inst.active_skin.clone()))
            .ok_or_else(|| "hero tint: no canonical rig selection".to_string())?;
        let slot_id = sid(&manual.slot);
        let def = state
            .definition_mut(&def_id)
            .map_err(|e| format!("hero tint {}: {e}", manual.slot))?;
        let skin = def
            .slot_rig
            .skin_mut(&active_skin)
            .ok_or_else(|| format!("hero tint {}: unknown skin '{active_skin}'", manual.slot))?;
        let mut entry = skin.entry(&slot_id).cloned().unwrap_or_default();
        entry.tint = Some(Color {
            r: tint[0],
            g: tint[1],
            b: tint[2],
            a: tint[3],
        });
        skin.set_entry(slot_id, entry);
        state.refresh_compat_view();
        state
            .validate()
            .map_err(|e| format!("hero tint {} validation: {e}", manual.slot))
    }

    /// Arte slot packing: pack the declared frames and prove
    /// the plan (sheets, rects, padding, fingerprint) validates.
    fn pack_atlas(&self) -> Result<AtlasPlan, String> {
        let sources: Vec<AtlasSource> = self
            .arte
            .frames
            .iter()
            .map(|f| AtlasSource::new(sid(f), 32, 32))
            .collect();
        let plan = pack_atlas(&sources, &PackOptions::default())
            .map_err(|e| format!("atlas packing: {e}"))?;
        plan.validate()
            .map_err(|e| format!("atlas validation: {e}"))?;
        Ok(plan)
    }

    /// Objetivo slot as a Gameplay Lab scenario: the hero, the
    /// three seeds crediting `semilla`, and the exit door that
    /// spends the confirmed total. Positions mirror the scene
    /// entities `crear_nivel` authors (ground-top walk line).
    fn escenario_lab(&self, ground_top: f64) -> LabScenario {
        let walk_y = (ground_top + 16.0) as f32;
        let mut scenario =
            LabScenario::new("nivel622-objetivo").with_behavior(LabBehaviorSpec::Player {
                entity: HERO_ID.to_string(),
                at: [HERO_START_X as f32, walk_y],
                speed: 200.0,
                jump_force: 400.0,
            });
        for (id, x) in SEMILLA_IDS.iter().zip(SEMILLA_XS) {
            scenario = scenario.with_behavior(LabBehaviorSpec::ResourcePickup {
                entity: id.to_string(),
                at: [x as f32, walk_y],
                resource: self.objetivo.recurso.clone(),
                amount: 1,
            });
        }
        scenario.with_behavior(LabBehaviorSpec::Door {
            entity: self.objetivo.entidad_salida.clone(),
            at: [SALIDA_X as f32, walk_y],
            resource: self.objetivo.recurso.clone(),
            cost: self.objetivo.total_semillas as i32,
            half_x: 32.0,
            half_y: 32.0,
        })
    }
}

/// Output of one blueprint generation: every slot's artifact
/// with manual adjustments already reapplied.
#[derive(Debug, Clone)]
pub struct NivelGenerado {
    /// Hero rig outcome (state + seeded report + colliders).
    pub heroe: CharacterBlueprintOutcome,
    /// Procedural tile world with manual cells reapplied.
    pub mundo: GeneratedWorld,
    /// Platformer fragment for the recorrido slot.
    pub fragmento: Value,
    /// Objetivo slot as a published Gameplay Lab scenario.
    pub lab: LabScenario,
    /// Lab recipe fingerprint of the published scenario.
    pub lab_fingerprint: String,
    /// Arte slot atlas plan (validated at pack time).
    pub atlas: AtlasPlan,
    /// Top surface y of the fragment ground (walk line base).
    pub ground_top: f64,
}

/// Reference-validation verdicts over one generation (AC1):
/// atlas frames resolve in the plan, the rig and its active
/// animation clip validate, and the tilemap tileset matches
/// the arte slot with the manual overrides in the grid.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferenciasValidadas {
    /// Every declared arte frame resolves in the atlas plan.
    pub atlas_ok: bool,
    /// Atlas frames packed and resolved.
    pub atlas_frames: usize,
    /// Rig state validates (skeleton, slot rig, skins, mesh).
    pub rig_ok: bool,
    /// Skeleton bone count of the validated rig.
    pub rig_huesos: usize,
    /// Clip names carried by the rig (idle, walk…).
    pub clips: Vec<String>,
    /// Active animation clip after manual selection.
    pub clip_activo: Option<String>,
    /// Active clip exists among the carried clips.
    pub animacion_ok: bool,
    /// Tilemap validates and its tileset matches the arte slot.
    pub tilemap_ok: bool,
    /// Tileset id observed on the derived tile layer.
    pub tileset_id: String,
    /// Solid cells in the effective (overridden) int grid.
    pub tile_celdas_solidas: usize,
}

/// Ground top surface from the fragment: the ground entity is
/// `BottomCenter`-anchored, so its top is translation + scale_y.
fn ground_top_of(fragmento: &Value) -> Result<f64, String> {
    let entities = fragmento["entities"]
        .as_array()
        .ok_or_else(|| "fragment: entities array missing".to_string())?;
    let ground = entities
        .iter()
        .find(|e| e["id"] == "ground")
        .ok_or_else(|| "fragment: ground entity missing".to_string())?;
    let transform = ground["components"]
        .as_array()
        .and_then(|cs| cs.iter().find(|c| c["type_id"] == "editor.Transform2D"))
        .ok_or_else(|| "fragment ground: Transform2D missing".to_string())?;
    let y = transform["values"]["translation"]["y"]
        .as_f64()
        .ok_or_else(|| "fragment ground: translation.y missing".to_string())?;
    let sy = transform["values"]["scale"]["y"]
        .as_f64()
        .ok_or_else(|| "fragment ground: scale.y missing".to_string())?;
    Ok(y + sy)
}

/// Validate every external reference of a generation against
/// the blueprint's arte slot (AC1). Any broken reference —
/// a declared frame missing from the plan, an active clip the
/// rig does not carry, a tileset drift — fails loud here
/// instead of surfacing after save.
pub fn validar_referencias(
    blueprint: &NivelBlueprint,
    generado: &NivelGenerado,
) -> Result<ReferenciasValidadas, String> {
    generado
        .atlas
        .validate()
        .map_err(|e| format!("atlas plan: {e}"))?;
    let atlas_ok = blueprint
        .arte
        .frames
        .iter()
        .all(|f| generado.atlas.frame_for(&sid(f)).is_some());
    check(
        atlas_ok,
        "atlas: a declared arte frame does not resolve in the plan".to_string(),
    )?;

    let state = &generado.heroe.state;
    state.validate().map_err(|e| format!("rig: {e}"))?;
    let clips: Vec<String> = state.clips.iter().map(|c| c.name.clone()).collect();
    let clip_activo = state.active_clip.clone();
    let animacion_ok = clip_activo
        .as_ref()
        .is_some_and(|active| clips.contains(active));

    generado
        .mundo
        .validate()
        .map_err(|e| format!("tilemap world: {e}"))?;
    let tileset_id = generado.mundo.tile_layer.tileset_id.as_str().to_string();
    let tilemap_ok = tileset_id == blueprint.arte.tileset_id
        && generado.mundo.manifest.tileset_id == blueprint.arte.tileset_id;

    Ok(ReferenciasValidadas {
        atlas_ok,
        atlas_frames: generado.atlas.frames.len(),
        rig_ok: true,
        rig_huesos: state.skeleton.bones.len(),
        clips,
        clip_activo,
        animacion_ok,
        tilemap_ok,
        tileset_id,
        tile_celdas_solidas: generado
            .mundo
            .int_grid
            .values
            .values()
            .filter(|c| editor_model::world_studio::is_solid_biome(c.value))
            .count(),
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Exit gate (AC3) and pure route replay (AC2)
// ─────────────────────────────────────────────────────────────────────────

/// Answer of one exit attempt (AC3): the exit responds exactly
/// once when the confirmed total is reached; earlier attempts
/// are blocked answers, later ones report `YaAbierta` without
/// producing a second response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespuestaSalida {
    /// Total not reached yet; `confirmadas` distinct seeds so far.
    Bloqueada { confirmadas: usize },
    /// This attempt reached the total: the single response.
    AbiertaUnaVez,
    /// The exit already answered; no second response is emitted.
    YaAbierta,
}

/// Idempotent seed-confirmation gate (AC3). Confirmations are
/// keyed by seed entity id, so delivering the same collection
/// event twice (sensor edge + `Pickup` despawn racing, TASK-613)
/// counts once: the confirmed set, never an event counter, is
/// the total the exit reads.
#[derive(Debug, Clone)]
pub struct GateSemillas {
    requeridas: Vec<String>,
    confirmadas: BTreeSet<String>,
    abierta: bool,
}

impl GateSemillas {
    /// Gate over the required seed ids, in declared order.
    pub fn nuevo(requeridas: &[&str]) -> Self {
        Self {
            requeridas: requeridas.iter().map(|s| s.to_string()).collect(),
            confirmadas: BTreeSet::new(),
            abierta: false,
        }
    }

    /// Confirm one seed collection. Re-confirming the same seed
    /// (same or new event id) is a no-op `Ok`; an unknown seed
    /// id fails loud instead of inflating the total.
    pub fn confirmar(&mut self, semilla: &str, _evento: u64) -> Result<(), String> {
        check(
            self.requeridas.iter().any(|r| r == semilla),
            format!(
                "gate: unknown seed '{semilla}' (required: {:?})",
                self.requeridas
            ),
        )?;
        self.confirmadas.insert(semilla.to_string());
        Ok(())
    }

    /// Distinct confirmed seeds so far — the only total the
    /// exit ever reads.
    pub fn total_confirmado(&self) -> usize {
        self.confirmadas.len()
    }

    /// Whether every required seed is confirmed.
    pub fn total_alcanzado(&self) -> bool {
        self.confirmadas.len() == self.requeridas.len()
    }

    /// Attempt the exit once (AC3): blocked until the total is
    /// reached, answered exactly once at the total, and
    /// `YaAbierta` thereafter.
    pub fn intentar_salida(&mut self) -> RespuestaSalida {
        if self.abierta {
            return RespuestaSalida::YaAbierta;
        }
        if !self.total_alcanzado() {
            return RespuestaSalida::Bloqueada {
                confirmadas: self.total_confirmado(),
            };
        }
        self.abierta = true;
        RespuestaSalida::AbiertaUnaVez
    }
}

/// One event of a route replay (AC2): a seed collection (with
/// its delivery event id, so duplicates are recognisable),
/// a hazard touch, or an exit attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventoRecorrido {
    /// Seed `semilla` collected, delivered as event `evento`.
    Semilla { semilla: String, evento: u64 },
    /// Hazard contact (defeat, unless the exit already opened).
    Hazard,
    /// Exit attempt.
    Salida,
}

/// Terminal classification of one route replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoRuta {
    /// Exit opened at the confirmed total.
    Victoria,
    /// Hazard touched before the exit opened.
    Derrota,
    /// Route ended with the match still in play.
    EnJuego,
}

/// Observable outcome of replaying one route (AC2/AC3 counts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InformeRecorrido {
    /// Terminal classification.
    pub resultado: ResultadoRuta,
    /// Distinct confirmed seeds at the terminal point.
    pub confirmadas_distintas: usize,
    /// Seed events ignored because that seed was already
    /// confirmed (same event delivered twice counts here).
    pub duplicados_ignorados: usize,
    /// Exit responses emitted: never more than one (AC3).
    pub respuestas_salida: usize,
    /// Exit attempts refused below the confirmed total.
    pub salida_bloqueada_veces: usize,
}

/// Replay one route deterministically over the gate (AC2):
/// events apply in order until a terminal outcome (hazard
/// defeat, or the single exit answer at the confirmed total);
/// events after the terminal point change nothing. Pure — the
/// same events always produce the same report, in the gallery
/// lane and in-process alike.
pub fn evaluar_recorrido(eventos: &[EventoRecorrido], requeridas: &[&str]) -> InformeRecorrido {
    let mut gate = GateSemillas::nuevo(requeridas);
    let mut vistos: HashSet<(String, u64)> = HashSet::new();
    let mut duplicados = 0usize;
    let mut respuestas = 0usize;
    let mut bloqueadas = 0usize;
    let mut resultado = ResultadoRuta::EnJuego;
    for evento in eventos {
        match evento {
            EventoRecorrido::Semilla { semilla, evento } => {
                let already = gate.confirmadas.contains(semilla);
                if already || !vistos.insert((semilla.clone(), *evento)) {
                    duplicados += 1;
                }
                // Unknown seeds are ignored by the replay (the
                // gate itself fails loud; a route naming a seed
                // outside the level simply never credits it).
                let _ = gate.confirmar(semilla, *evento);
            }
            EventoRecorrido::Hazard => {
                resultado = ResultadoRuta::Derrota;
                break;
            }
            EventoRecorrido::Salida => match gate.intentar_salida() {
                RespuestaSalida::AbiertaUnaVez => {
                    respuestas += 1;
                    resultado = ResultadoRuta::Victoria;
                    break;
                }
                RespuestaSalida::Bloqueada { .. } => bloqueadas += 1,
                RespuestaSalida::YaAbierta => {}
            },
        }
    }
    InformeRecorrido {
        resultado,
        confirmadas_distintas: gate.total_confirmado(),
        duplicados_ignorados: duplicados,
        respuestas_salida: respuestas,
        salida_bloqueada_veces: bloqueadas,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Scene creation (TASK-620 surface) + save/reopen validation (AC1)
// ─────────────────────────────────────────────────────────────────────────

/// Consumer request for creating the editable level scene.
#[derive(Debug, Clone)]
pub struct NivelRequest {
    /// Project directory holding the scene layout (created if absent).
    pub project_dir: PathBuf,
    /// Logical store path of the scene.
    pub scene_path: String,
    /// Stable identifier stored in the scene document.
    pub scene_id: String,
    /// Human-readable scene name.
    pub scene_name: String,
}

impl NivelRequest {
    /// Request with the TASK-622 defaults.
    pub fn new(project_dir: PathBuf) -> Self {
        Self {
            project_dir,
            scene_path: "scenes/nivel622.scene.json".to_string(),
            scene_id: "nivel622-main".to_string(),
            scene_name: "KIT-03 editable level".to_string(),
        }
    }
}

/// Observable result of one level creation + reopen validation.
#[derive(Debug, Clone, PartialEq)]
pub struct NivelReport {
    /// Logical store path of the scene.
    pub scene_path: String,
    /// Stable scene identifier, identical before and after reopen.
    pub scene_id: String,
    /// Blueprint seed used.
    pub seed: u64,
    /// Blueprint record fingerprint (canonical JSON revision).
    pub blueprint_fingerprint: String,
    /// Gameplay Lab fingerprint of the objetivo slot.
    pub lab_fingerprint: String,
    /// Content revision at the end (after reopen).
    pub final_revision: String,
    /// Entities in the reopened document.
    pub entity_count: usize,
    /// Reference verdicts validated before save.
    pub referencias: ReferenciasValidadas,
    /// Every registered manual adjustment is present in the
    /// reopened document (hero appearance + world cells).
    pub ajuste_manual_preservado: bool,
}

/// `game.PlatformCollider` values for a fragment surface from
/// its sprite box (same half-extent rule as TASK-621):
/// `ground` solid, `platform_0` one-way, other platforms solid.
fn collider_values_for(entity_id: &str, transform_values: &Value) -> Value {
    let scale_x = transform_values["scale"]["x"].as_f64().unwrap_or(0.0);
    let scale_y = transform_values["scale"]["y"].as_f64().unwrap_or(0.0);
    let anchor_y = if entity_id == "ground" {
        scale_y / 2.0
    } else {
        0.0
    };
    json!({
        "half_width": scale_x / 2.0,
        "half_height": scale_y / 2.0,
        "anchor_x": 0.0,
        "anchor_y": anchor_y,
        "one_way": entity_id == "platform_0",
    })
}

fn transform_component(x: f64, y: f64, sx: f64, sy: f64) -> ComponentInstance {
    ComponentInstance {
        type_id: ComponentTypeId::new("editor.Transform2D"),
        values: json!({
            "rotation": 0,
            "scale": {"x": sx, "y": sy},
            "translation": {"x": x, "y": y},
        }),
    }
}

fn sprite_component(r: f64, g: f64, b: f64, anchor: &str) -> ComponentInstance {
    ComponentInstance {
        type_id: ComponentTypeId::new("editor.Sprite2D"),
        values: json!({
            "anchor": anchor,
            "color": {"a": 1.0, "b": b, "g": g, "r": r},
        }),
    }
}

fn visible_component() -> ComponentInstance {
    ComponentInstance {
        type_id: ComponentTypeId::new("editor.Visible"),
        values: json!({"visible": true}),
    }
}

/// Create the editable level scene for `blueprint` in
/// `request.project_dir`: generate every slot, author the
/// fragment entities with kit colliders, the hero (manual jump
/// velocity when registered), three seeds, hazard and exit,
/// persist rig/world/blueprint records into the document,
/// save guarded, then reopen through a fresh service and
/// prove every reference and manual adjustment survived.
pub fn crear_nivel(
    request: &NivelRequest,
    blueprint: &NivelBlueprint,
) -> Result<NivelReport, String> {
    let path = request.scene_path.as_str();
    let generado = blueprint.generar()?;
    let referencias = validar_referencias(blueprint, &generado)?;
    check(
        referencias.animacion_ok && referencias.tilemap_ok,
        format!("pre-save reference validation failed: {referencias:?}"),
    )?;

    let service =
        SceneService::open_project(&request.project_dir).map_err(|e| step("open_project", e))?;
    let created = service
        .create(path, &request.scene_id, Some(request.scene_name.clone()))
        .map_err(|e| step("create", e))?;
    check(
        created.scene_id == request.scene_id && created.entity_count == 0,
        format!("create: unexpected summary {created:?}"),
    )?;
    let mut revision = created.revision.clone();

    // Recorrido slot: fragment entities + kit colliders.
    let fragment_entities = generado.fragmento["entities"]
        .as_array()
        .ok_or_else(|| "fragment: entities array missing".to_string())?;
    for entry in fragment_entities {
        let id = entry["id"].as_str().unwrap_or_default().to_string();
        let name = entry["name"].as_str().unwrap_or_default().to_string();
        let raw_components = entry["components"]
            .as_array()
            .ok_or_else(|| format!("fragment entity {id}: components missing"))?;
        let mut components: Vec<ComponentInstance> = Vec::new();
        let mut transform_values: Option<Value> = None;
        for raw in raw_components {
            let type_id = raw["type_id"]
                .as_str()
                .ok_or_else(|| format!("fragment entity {id}: type_id missing"))?
                .to_string();
            if type_id == "editor.Transform2D" {
                transform_values = Some(raw["values"].clone());
            }
            components.push(ComponentInstance {
                type_id: ComponentTypeId::new(&type_id),
                values: raw["values"].clone(),
            });
        }
        if id == "ground" || id.starts_with("platform_") {
            let values = transform_values
                .as_ref()
                .ok_or_else(|| format!("fragment entity {id}: Transform2D missing"))?;
            components.push(ComponentInstance {
                type_id: ComponentTypeId::new("game.PlatformCollider"),
                values: collider_values_for(&id, values),
            });
        }
        let (info, _) = service
            .create_entity(path, &id, &name, components, Some(&revision))
            .map_err(|e| step(&format!("create_entity({id})"), e))?;
        revision = info.revision;
    }

    let walk_y = generado.ground_top + 16.0;
    let jump_velocity = blueprint
        .recorrido
        .hero_jump_velocity_manual
        .unwrap_or(650.0);
    // Hero standing on the ground at the recorrido start.
    let hero_components = vec![
        transform_component(HERO_START_X, walk_y, 32.0, 32.0),
        sprite_component(0.95, 0.4, 0.6, "Center"),
        visible_component(),
        ComponentInstance {
            type_id: ComponentTypeId::new("game.PlayerController"),
            values: json!({"speed": 200.0, "jump_force": 400.0}),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("game.PlatformProfile"),
            values: json!({
                "gravity": 1400.0,
                "max_fall_speed": 900.0,
                "jump_velocity": jump_velocity,
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("game.PlatformCollider"),
            values: json!({
                "half_width": 16.0, "half_height": 16.0,
                "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false,
            }),
        },
    ];
    let (info, _) = service
        .create_entity(path, HERO_ID, "Player", hero_components, Some(&revision))
        .map_err(|e| step("create_entity(hero)", e))?;
    revision = info.revision;

    // Objetivo slot entities: three seeds on the walk line,
    // one hazard guarding the far stretch, one exit.
    for (id, x) in SEMILLA_IDS.iter().zip(SEMILLA_XS) {
        let components = vec![
            transform_component(x, walk_y, 16.0, 16.0),
            sprite_component(0.95, 0.85, 0.2, "Center"),
            visible_component(),
        ];
        let (info, _) = service
            .create_entity(path, id, "Pickup", components, Some(&revision))
            .map_err(|e| step(&format!("create_entity({id})"), e))?;
        revision = info.revision;
    }
    for (id, name, x, rgb) in [
        (HAZARD_ID, "Hazard", HAZARD_X, (0.9, 0.2, 0.2)),
        (SALIDA_ID, "Goal", SALIDA_X, (0.2, 0.9, 0.4)),
    ] {
        let components = vec![
            transform_component(x, walk_y, 32.0, 32.0),
            sprite_component(rgb.0, rgb.1, rgb.2, "Center"),
            visible_component(),
        ];
        let (info, _) = service
            .create_entity(path, id, name, components, Some(&revision))
            .map_err(|e| step(&format!("create_entity({id})"), e))?;
        revision = info.revision;
    }

    // Persist the slot records into the document extension bag
    // (rig via the blueprint applier, world via its studio key,
    // blueprint record verbatim), then save guarded.
    let (info_open, mut doc) = service
        .open(path)
        .map_err(|e| step("open(for records)", e))?;
    check(
        info_open.revision == revision,
        "open(for records): revision drifted from authoring".to_string(),
    )?;
    editor_model::character_blueprint::apply_blueprint_to_document(&mut doc, &generado.heroe);
    doc.set_world_studio(Some(blueprint.recorrido.world_state.clone()));
    doc.extension_data.insert(
        BLUEPRINT_KEY.to_string(),
        serde_json::to_value(blueprint).map_err(|e| format!("blueprint record: {e}"))?,
    );
    let saved = service
        .save(path, &doc, Some(&info_open.revision))
        .map_err(|e| step("save(records)", e))?;

    // Reopen fresh and validate references from disk (AC1).
    let reopened = SceneService::open_project(&request.project_dir)
        .map_err(|e| step("open_project(reopen)", e))?;
    let (info_re, doc_re) = reopened.open(path).map_err(|e| step("open(reopen)", e))?;
    check(
        info_re.scene_id == request.scene_id && info_re.revision == saved.revision,
        format!(
            "reopen: identity/revision drifted: {} / {}",
            info_re.scene_id, info_re.revision
        ),
    )?;
    let ajuste_manual_preservado = check_stored_adjustments(blueprint, &doc_re)?;
    check(
        ajuste_manual_preservado,
        "reopen: a registered manual adjustment did not survive save".to_string(),
    )?;

    Ok(NivelReport {
        scene_path: path.to_string(),
        scene_id: info_re.scene_id.clone(),
        seed: blueprint.seed,
        blueprint_fingerprint: blueprint.fingerprint(),
        lab_fingerprint: generado.lab_fingerprint.clone(),
        final_revision: info_re.revision.clone(),
        entity_count: doc_re.entities.len(),
        referencias,
        ajuste_manual_preservado,
    })
}

/// Validate the reopened document: stored rig validates and
/// carries every manual substitution/tint/selection, stored
/// world regenerates with every manual cell, and the stored
/// blueprint record equals the authored blueprint.
fn check_stored_adjustments(
    blueprint: &NivelBlueprint,
    doc: &editor_model::document::SceneDocument,
) -> Result<bool, String> {
    let rig = doc
        .rig_studio()
        .ok_or_else(|| "reopen: stored rig missing".to_string())?;
    rig.validate()
        .map_err(|e| format!("reopen rig validation: {e}"))?;
    if let Some(skin) = &blueprint.heroe.skin_activa_manual {
        check(
            rig.active_skin.as_str() == skin,
            format!("reopen: active skin {} != manual {skin}", rig.active_skin),
        )?;
    }
    if let Some(clip) = &blueprint.heroe.clip_activo_manual {
        check(
            rig.active_clip.as_deref() == Some(clip.as_str()),
            format!("reopen: active clip {:?} != manual {clip}", rig.active_clip),
        )?;
    }
    let active_skin = rig
        .slot_rig
        .skin(&rig.active_skin)
        .ok_or_else(|| "reopen: active skin missing".to_string())?;
    for manual in &blueprint.heroe.sustituciones_manuales {
        let entry = active_skin
            .entry(&sid(&manual.slot))
            .ok_or_else(|| format!("reopen: no entry for manual slot {}", manual.slot))?;
        let expected = manual.attachment.as_deref().map(sid);
        check(
            entry.attachment == expected,
            format!(
                "reopen: slot {} attachment {:?} != manual {:?}",
                manual.slot, entry.attachment, expected
            ),
        )?;
        if let Some(tint) = manual.tint {
            let stored = entry
                .tint
                .ok_or_else(|| format!("reopen: slot {} lost its manual tint", manual.slot))?;
            check(
                (stored.r - tint[0]).abs() < 1e-6
                    && (stored.g - tint[1]).abs() < 1e-6
                    && (stored.b - tint[2]).abs() < 1e-6
                    && (stored.a - tint[3]).abs() < 1e-6,
                format!("reopen: slot {} tint drifted", manual.slot),
            )?;
        }
    }

    let world_state = doc
        .world_studio()
        .ok_or_else(|| "reopen: stored world state missing".to_string())?;
    let world = regenerate_from_state(&world_state)
        .map_err(|e| format!("reopen world regeneration: {e}"))?;
    world
        .validate()
        .map_err(|e| format!("reopen world validation: {e}"))?;
    for ov in &world_state.overrides {
        check(
            world.value_at(ov.cell.0, ov.cell.1) == ov.value,
            format!("reopen: manual cell {:?} drifted", ov.cell),
        )?;
    }
    check(
        world.tile_layer.tileset_id.as_str() == blueprint.arte.tileset_id,
        "reopen: tilemap tileset drifted from the arte slot".to_string(),
    )?;

    let stored: NivelBlueprint = serde_json::from_value(
        doc.extension_data
            .get(BLUEPRINT_KEY)
            .cloned()
            .ok_or_else(|| "reopen: blueprint record missing".to_string())?,
    )
    .map_err(|e| format!("reopen blueprint record: {e}"))?;
    check(
        &stored == blueprint,
        "reopen: stored blueprint record differs from the authored blueprint".to_string(),
    )?;
    Ok(true)
}
