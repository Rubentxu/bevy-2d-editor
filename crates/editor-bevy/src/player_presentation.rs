//! Player presentation resolution (TASK-584, PG-14): making the
//! exported game *look and sound* like the authored scene.
//!
//! The exported Player must not substitute drawings, freeze
//! animations, or ship WAV files nobody consumes. This module is
//! the presentation half of that contract, kept deliberately thin
//! and pure so the windowed binary (TASK-575 `play-window`) can
//! wire it without owning any presentation logic itself:
//!
//! - **Sprites / atlas crops.** [`resolve_sprite`] turns authored
//!   `editor.Sprite2D` values (asset, color incl. alpha, anchor,
//!   clip binding) plus the scene clip definitions into the exact
//!   crop the Player must blit: atlas rect, sheet-normalized UV,
//!   tint/transparency and size. It mirrors the preview semantics
//!   (`preview_runtime`): an empty asset is a color quad, a bound
//!   clip shows its frame at the sampled instant, an unbound asset
//!   shows the whole image — never a silent magenta substitute
//!   (unresolvable assets surface through the package check and
//!   the support diagnostics instead).
//! - **Two clip instants.** [`clip_sample_instants`] picks the
//!   first instant and the second-frame instant of a clip; tests
//!   sample both to prove the animation actually moves.
//! - **Font.** [`resolve_font`] validates a declared HUD font
//!   asset (extension + presence among package references).
//!   No shipped scene declares a font today (the Player HUD is
//!   window-title text); the resolver covers the declaration when
//!   a scene adds one.
//! - **Pickup effect.** [`pickup_effect_for`] describes the
//!   TASK-569 burst (fragment count/life/size are the
//!   `gameplay-runtime` constants, re-exported, never copied
//!   numbers) sourced from the pickup's own resolved sprite.
//! - **Explicit support.** [`diagnose_presentation`] emits
//!   `game.plan`-vocabulary diagnostics ([`PlanDiagnostic`]) for
//!   rig / shader preset / plugin / font declarations that have
//!   no *explicitly declared* support. Absence of a declaration
//!   is not support: the caller must opt in.
//! - **Audio cues.** [`AudioCueBus`] fires exactly one WAV per
//!   gameplay event (jump impulse, pickup, victory) — duplicates
//!   for the same event id are ignored — and keeps the game
//!   playable without an audio device: cues are recorded silent
//!   with a warning. Audible playback itself is **NOT_RUN**
//!   headless (no output device in CI/sandbox; same declaration
//!   as TASK-226): what is proven is event → WAV asset →
//!   consumer (`AudioPlayer` in tests, which carry the Bevy
//!   `audio` feature; the shipped library has no audio feature,
//!   so the bus is pure data and the windowed binary supplies
//!   the playback backend).
//! - **Package references & licences.** [`verify_package`]
//!   checks that every referenced file exists inside the
//!   transferred folder (TASK-580 layout) and that
//!   `LICENSES.txt` covers each reference by name.
//!
//! Presentation is a read-only observer: every function here
//! takes authored data by reference and returns new data.
//! Nothing here writes transforms, velocities, score or
//! outcome — the tests prove trajectory/score invariance over
//! the real gameplay stack.
//!
//! Wiring note: `play-window` is owned by TASK-578 right now.
//! Registering the bus/cue spawns there is a five-line follow-up
//! once that task lands (construct the bus from the campaign
//! cue bank, call [`AudioCueBus::fire`] on the same transitions
//! [`cues_for_transition`] derives); this module ships proven
//! and ready for that registration.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use bevy::prelude::Rect;
#[cfg(not(target_arch = "wasm32"))]
use editor_application::doctor::game_plan::{
    PlanDiagnostic, PlanDiagnosticKind, PlanDiagnosticSeverity,
};
#[cfg(target_arch = "wasm32")]
use serde::{Deserialize, Serialize};
use editor_model::animation_clip::{AnimationClip, AtlasRect};
use editor_model::audio_synth::{AudioPreset, render_audio};
use editor_model::sprite_material::SpriteMaterialSpec;
use serde_json::Value;

// wasm32 mirror of the `game.plan` diagnostic vocabulary
// (TASK-591): `doctor::game_plan` is `cfg(not(target_arch =
// "wasm32"))`, so the wasm32 build defines field-identical
// local types; the native build always uses the canonical
// `editor_application` types above and never these.
#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanDiagnosticSeverity {
    /// Blocking error: distribution must not proceed.
    Error,
    /// Cosmetic warning: semantics are dropped or noted, but the
    /// plan stays distributable.
    Warning,
}

#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanDiagnosticKind {
    /// A `rust-controller` node (or an unknown logic node type)
    /// has no supported implementation in the template.
    UnsupportedController,
    /// A referenced graphic/audio format cannot be consumed.
    UnsupportedGraphic,
    /// A component type has no schema (plugin not installed).
    UnsupportedPlugin,
    /// A referenced file does not exist in the snapshot.
    MissingFile,
    /// A document does not parse or its version is unsupported.
    IncompatibleFormat,
    /// A scene/entity/asset/graph/schema id is declared twice.
    DuplicateId,
    /// Authoring semantics that export drops (editorial-only
    /// components, orphaned overrides, stale asset pins).
    SemanticLoss,
    /// The profile destination has no player template.
    MissingTemplate,
    /// The declared start scene does not resolve.
    InvalidStartScene,
    /// A discovered scene is not part of the ordered plan.
    UnreachableScene,
}

#[cfg(target_arch = "wasm32")]
impl PlanDiagnosticKind {
    /// Stable snake_case token (the serde spelling).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedController => "unsupported_controller",
            Self::UnsupportedGraphic => "unsupported_graphic",
            Self::UnsupportedPlugin => "unsupported_plugin",
            Self::MissingFile => "missing_file",
            Self::IncompatibleFormat => "incompatible_format",
            Self::DuplicateId => "duplicate_id",
            Self::SemanticLoss => "semantic_loss",
            Self::MissingTemplate => "missing_template",
            Self::InvalidStartScene => "invalid_start_scene",
            Self::UnreachableScene => "unreachable_scene",
        }
    }

    /// Severity of this kind: errors block, warnings do not.
    pub fn severity(self) -> PlanDiagnosticSeverity {
        match self {
            Self::SemanticLoss | Self::UnreachableScene => PlanDiagnosticSeverity::Warning,
            _ => PlanDiagnosticSeverity::Error,
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanDiagnostic {
    /// Diagnostic kind.
    pub kind: PlanDiagnosticKind,
    /// Panic-free serde alias of the kind token (same snake_case).
    pub code: String,
    /// Severity (`"error"` blocking, `"warning"` cosmetic).
    pub severity: PlanDiagnosticSeverity,
    /// Whether this diagnostic blocks distribution.
    pub blocking: bool,
    /// Store path of the declaring file, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_path: Option<String>,
    /// In-file reference of the declaration, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_ref: Option<String>,
    /// Referenced target (id, path or format), when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Human/agent-readable explanation.
    pub message: String,
    /// Concrete remediation hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Audible-listening status of this module's evidence: proving
/// the WAV reaches a consumer (asset + `AudioPlayer`) is not
/// hearing it. Declared NOT_RUN wherever no output device exists.
pub const AUDIO_LISTENING_STATUS: &str = "NOT_RUN audible (no output device in headless runs); event -> WAV -> AudioPlayer consumer proven";

/// Fallback color-quad size for an empty sprite asset, mirroring
/// `preview_runtime::build_sprite_from_values` (100×100).
pub const COLOR_QUAD_SIZE_PX: f32 = 100.0;

/// One resolved sprite: exactly what the Player must blit.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSprite {
    /// Image asset reference for the blit (the clip's atlas when
    /// a clip is bound, else the sprite's own asset; empty for a
    /// color quad).
    pub asset: String,
    /// Atlas crop inside `asset`, when a clip frame applies.
    pub rect: Option<AtlasRect>,
    /// Sheet-normalized `[u0, v0, u1, v1]` (image space, v down)
    /// of `rect`, when the sheet size is known.
    pub uv: Option<[f32; 4]>,
    /// Tint as `[r, g, b, a]` in `0..=1` (authored `color`).
    pub tint: [f32; 4],
    /// Authored/custom blit size in px; `None` = natural image
    /// size (a resolved asset or clip frame).
    pub custom_size: Option<[f32; 2]>,
    /// Authored anchor token (`"Center"` when absent).
    pub anchor: String,
    /// Clip name bound by the sprite, when any.
    pub clip: Option<String>,
}

impl ResolvedSprite {
    /// Authored transparency: the tint alpha, verbatim.
    pub fn alpha(&self) -> f32 {
        self.tint[3]
    }
}

/// Tint from authored Sprite2D `color` values (missing fields
/// default to 1, mirroring the preview mapping), clamped.
fn tint_from_values(values: &Value) -> [f32; 4] {
    let channel = |name: &str| -> f32 {
        values
            .get("color")
            .and_then(|c| c.get(name))
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0) as f32
    };
    let clamp01 = |v: f32| v.clamp(0.0, 1.0);
    [
        clamp01(channel("r")),
        clamp01(channel("g")),
        clamp01(channel("b")),
        clamp01(channel("a")),
    ]
}

/// Sheet-normalized UV of an atlas rect (v down image space,
/// the `atlas_uv_rect` convention in `editor_model::atlas`).
pub fn uv_for_rect(rect: AtlasRect, sheet_w: u32, sheet_h: u32) -> Option<[f32; 4]> {
    if sheet_w == 0 || sheet_h == 0 {
        return None;
    }
    Some([
        rect.x as f32 / sheet_w as f32,
        rect.y as f32 / sheet_h as f32,
        (rect.x + rect.w) as f32 / sheet_w as f32,
        (rect.y + rect.h) as f32 / sheet_h as f32,
    ])
}

/// Authored atlas rect (top-left origin, px) → Bevy sprite rect.
/// Bevy's UV origin is the image's top-left texel, so no Y flip.
pub fn atlas_rect_to_bevy(rect: AtlasRect) -> Rect {
    Rect::new(
        rect.x as f32,
        rect.y as f32,
        (rect.x + rect.w) as f32,
        (rect.y + rect.h) as f32,
    )
}

/// The two proving instants of a clip: start and the moment the
/// second frame becomes visible (clamped for one-frame clips).
/// Sampling both must yield different crops for any clip whose
/// frames differ — the static-animation regression guard.
pub fn clip_sample_instants(clip: &AnimationClip) -> [u64; 2] {
    let second = u64::from(clip.frame_duration_ms);
    [0, second]
}

/// Resolve authored `editor.Sprite2D` values at playback instant
/// `at_ms` (clip-local elapsed milliseconds). Pure: reads
/// `values`/`clips`, never mutates them, and touches no gameplay
/// state. Semantics mirror the preview (see module docs).
pub fn resolve_sprite(
    values: &Value,
    clips: &[AnimationClip],
    sheet_size: Option<(u32, u32)>,
    at_ms: u64,
) -> ResolvedSprite {
    let tint = tint_from_values(values);
    let anchor = values
        .get("anchor")
        .and_then(|v| v.as_str())
        .unwrap_or("Center")
        .to_string();
    let asset = values
        .get("asset")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let clip_name = values
        .get("clip")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);

    if let Some(name) = &clip_name
        && let Some(clip) = clips.iter().find(|c| &c.name == name)
        && let Some(frame) = clip.frame_at(at_ms)
    {
        let image = if clip.atlas.trim().is_empty() {
            asset.clone()
        } else {
            clip.atlas.clone()
        };
        let uv = sheet_size.and_then(|(w, h)| uv_for_rect(frame, w, h));
        return ResolvedSprite {
            asset: image,
            rect: Some(frame),
            uv,
            tint,
            custom_size: None,
            anchor,
            clip: clip_name,
        };
    }

    if asset.is_empty() {
        return ResolvedSprite {
            asset,
            rect: None,
            uv: None,
            tint,
            custom_size: Some([COLOR_QUAD_SIZE_PX, COLOR_QUAD_SIZE_PX]),
            anchor,
            clip: clip_name,
        };
    }

    ResolvedSprite {
        asset,
        rect: None,
        uv: None,
        tint,
        custom_size: None,
        anchor,
        clip: clip_name,
    }
}

/// Outcome of resolving a declared HUD font asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontResolution {
    /// Declared font asset reference, when resolution succeeded.
    pub font_asset: Option<String>,
    /// Actionable diagnostics (empty on success / no declaration).
    pub diagnostics: Vec<PlanDiagnostic>,
}

/// Font file extensions the Player can consume.
pub const SUPPORTED_FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "woff", "woff2"];

/// Resolve the optional `font`/`font_asset` declaration of a
/// text-bearing values bag against the package references.
/// No declaration → no font, no diagnostic. A declaration must
/// use a consumable extension and be shipped in the package.
pub fn resolve_font(values: &Value, package_references: &BTreeSet<String>) -> FontResolution {
    let declared = ["font", "font_asset"]
        .iter()
        .find_map(|key| values.get(*key).and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(font) = declared else {
        return FontResolution {
            font_asset: None,
            diagnostics: Vec::new(),
        };
    };
    let extension = font.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !SUPPORTED_FONT_EXTENSIONS.contains(&extension.as_str()) {
        return FontResolution {
            font_asset: None,
            diagnostics: vec![diagnostic(
                PlanDiagnosticKind::UnsupportedGraphic,
                None,
                Some(font.to_string()),
                format!("declared font '{font}' is not a consumable font file"),
                format!(
                    "ship the HUD font as one of {} (or remove the declaration)",
                    SUPPORTED_FONT_EXTENSIONS.join(", ")
                ),
            )],
        };
    }
    if !package_references.contains(font) {
        return FontResolution {
            font_asset: None,
            diagnostics: vec![diagnostic(
                PlanDiagnosticKind::MissingFile,
                None,
                Some(font.to_string()),
                format!("declared font '{font}' is not part of the transferred package"),
                "add the font file to the package references (TASK-580 folder) or remove the declaration"
                    .to_string(),
            )],
        };
    }
    FontResolution {
        font_asset: Some(font.to_string()),
        diagnostics: Vec::new(),
    }
}

/// Build one `game.plan`-vocabulary diagnostic (severity and
/// blocking derived from the kind, exactly as the plan does).
pub fn diagnostic(
    kind: PlanDiagnosticKind,
    origin_ref: Option<String>,
    reference: Option<String>,
    message: String,
    hint: String,
) -> PlanDiagnostic {
    let severity = kind.severity();
    PlanDiagnostic {
        kind,
        code: kind.as_str().to_string(),
        severity,
        blocking: matches!(severity, PlanDiagnosticSeverity::Error),
        origin_path: None,
        origin_ref,
        reference,
        message,
        hint: Some(hint),
    }
}

/// The pickup effect the Player spawns when a pickup is
/// collected: the TASK-569 burst, sourced from the pickup's own
/// resolved sprite. Fragment count/life/size are the
/// `gameplay-runtime` constants (single source of truth).
#[derive(Debug, Clone, PartialEq)]
pub struct PickupEffect {
    /// Fragments per burst (`gameplay_runtime` const).
    pub fragments: usize,
    /// Fragment lifetime, seconds (`gameplay_runtime` const).
    pub life_secs: f32,
    /// Initial fragment size, px square (`gameplay_runtime` const).
    pub fragment_size_px: f32,
    /// Gold tint `[r, g, b, a]` the burst fragments carry.
    pub tint: [f32; 4],
    /// Source sprite asset (pickup's image/atlas, verbatim).
    pub source_asset: String,
    /// Source atlas crop, when the pickup sprite is clipped.
    pub source_rect: Option<AtlasRect>,
}

/// Gold burst tint, matching `spawn_pickup_burst`.
pub const PICKUP_BURST_TINT: [f32; 4] = [0.95, 0.85, 0.2, 1.0];

/// Describe the pickup effect for a resolved pickup sprite.
pub fn pickup_effect_for(sprite: &ResolvedSprite) -> PickupEffect {
    PickupEffect {
        fragments: gameplay_runtime::collision::BURST_FRAGMENTS,
        life_secs: gameplay_runtime::collision::BURST_LIFE_SECS,
        fragment_size_px: gameplay_runtime::collision::BURST_FRAGMENT_SIZE,
        tint: PICKUP_BURST_TINT,
        source_asset: sprite.asset.clone(),
        source_rect: sprite.rect,
    }
}

/// Support the caller *explicitly* declares for the Player.
/// Anything not declared here is diagnosed, never assumed.
#[derive(Debug, Clone)]
pub struct PresentationSupport {
    /// True only when the caller wires rig playback into the
    /// Player and says so.
    pub rig_explicitly_supported: bool,
    /// Shader material preset names the Player can apply
    /// (authored spelling, e.g. `"Flash"`).
    pub supported_shader_presets: BTreeSet<String>,
    /// Plugin component type ids the Player registers.
    pub supported_plugins: BTreeSet<String>,
    /// Font asset references the Player can load.
    pub supported_fonts: BTreeSet<String>,
}

impl Default for PresentationSupport {
    /// The Player ships the Flash/Dissolve sprite materials
    /// (TASK-58 adapters); rig, plugins and fonts need an
    /// explicit declaration on top of that baseline.
    fn default() -> Self {
        Self {
            rig_explicitly_supported: false,
            supported_shader_presets: ["None", "Flash", "Dissolve"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            supported_plugins: BTreeSet::new(),
            supported_fonts: BTreeSet::new(),
        }
    }
}

/// One entity's presentation-relevant declarations.
#[derive(Debug, Clone, Default)]
pub struct PresentationDecl {
    /// Entity label for `origin_ref`.
    pub entity: String,
    /// Component type id (`editor.Sprite2D`, a rig type, a plugin…).
    pub component_type: String,
    /// Shader material preset the entity declares, when any.
    pub shader_preset: Option<String>,
    /// Whether the entity uses a rig.
    pub uses_rig: bool,
    /// Plugin component type id, when the declaration is a plugin.
    pub plugin_id: Option<String>,
    /// Declared font asset, when any.
    pub font_asset: Option<String>,
}

/// Extract a [`PresentationDecl`] from authored component values:
/// material preset (including an unsupported spelling, via
/// `SpriteMaterialSpec::from_values_owned`), font declaration,
/// and a `rig` marker (component type or a `rig`/`skeleton`
/// values key).
pub fn decl_from_values(entity: &str, component_type: &str, values: &Value) -> PresentationDecl {
    let parsed = SpriteMaterialSpec::from_values_owned(values);
    let shader_preset = parsed.unsupported_preset.or_else(|| {
        let preset = parsed.spec.preset.as_str();
        (!preset.is_empty() && preset != "None").then(|| preset.to_string())
    });
    let font_asset = ["font", "font_asset"]
        .iter()
        .find_map(|key| values.get(*key).and_then(|v| v.as_str()))
        .map(str::to_string);
    let uses_rig = component_type.to_ascii_lowercase().contains("rig")
        || values.get("rig").is_some()
        || values.get("skeleton").is_some();
    PresentationDecl {
        entity: entity.to_string(),
        component_type: component_type.to_string(),
        shader_preset,
        uses_rig,
        plugin_id: None,
        font_asset,
    }
}

/// Diagnose every declaration without explicit support, in
/// `game.plan` vocabulary. Each diagnostic names the entity,
/// the reference and a concrete remediation hint.
pub fn diagnose_presentation(
    decls: &[PresentationDecl],
    support: &PresentationSupport,
) -> Vec<PlanDiagnostic> {
    let mut out = Vec::new();
    for decl in decls {
        let origin = Some(format!("{}:{}", decl.entity, decl.component_type));
        if decl.uses_rig && !support.rig_explicitly_supported {
            out.push(diagnostic(
                PlanDiagnosticKind::UnsupportedGraphic,
                origin.clone(),
                Some("rig".to_string()),
                format!(
                    "entity '{}' uses a rig, but the Player declares no rig support; the export would show a substituted drawing",
                    decl.entity
                ),
                "declare rig support in PresentationSupport (wire rig playback into the Player) or bake the rig before export"
                    .to_string(),
            ));
        }
        if let Some(preset) = &decl.shader_preset
            && !preset.is_empty()
            && preset != "None"
            && !support.supported_shader_presets.contains(preset)
        {
            out.push(diagnostic(
                PlanDiagnosticKind::UnsupportedGraphic,
                origin.clone(),
                Some(preset.clone()),
                format!(
                    "entity '{}' declares shader preset '{preset}', which the Player cannot apply",
                    decl.entity
                ),
                format!(
                    "add '{preset}' to the supported shader presets or change the material to one of: {}",
                    support
                        .supported_shader_presets
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
        if let Some(plugin) = &decl.plugin_id
            && !support.supported_plugins.contains(plugin)
        {
            out.push(diagnostic(
                PlanDiagnosticKind::UnsupportedPlugin,
                origin.clone(),
                Some(plugin.clone()),
                format!(
                    "entity '{}' needs plugin '{plugin}', which is not registered in the Player",
                    decl.entity
                ),
                format!(
                    "register plugin '{plugin}' in the Player or declare it in PresentationSupport.supported_plugins"
                ),
            ));
        }
        if let Some(font) = &decl.font_asset
            && !support.supported_fonts.contains(font)
        {
            out.push(diagnostic(
                PlanDiagnosticKind::UnsupportedGraphic,
                origin,
                Some(font.clone()),
                format!(
                    "entity '{}' declares font '{font}', which the Player cannot load",
                    decl.entity
                ),
                format!(
                    "declare '{font}' in PresentationSupport.supported_fonts and ship the file in the package"
                ),
            ));
        }
    }
    out
}

/// Gameplay audio events the Player must sound exactly once
/// per occurrence. Slugs are the campaign file stems
/// (`examples/lumi/campana/audio/<slug>.wav`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioCue {
    /// Jump impulse (rising edge of the jump input).
    Jump,
    /// Pickup collected (score increment).
    Pickup,
    /// Match outcome becomes win.
    Victory,
}

impl AudioCue {
    /// Campaign file stem for this cue.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Jump => "salto",
            Self::Pickup => "recogida",
            Self::Victory => "victoria",
        }
    }

    /// Package-relative reference of this cue's WAV.
    pub fn asset_ref(self) -> String {
        format!("audio/{}.wav", self.slug())
    }

    /// All cues, in campaign declaration order.
    pub const ALL: [Self; 3] = [Self::Jump, Self::Pickup, Self::Victory];
}

/// One ready-to-consume WAV entry of the cue bank.
#[derive(Debug, Clone)]
pub struct CueBankEntry {
    /// Package-relative WAV reference.
    pub asset_ref: String,
    /// Canonical PCM16 mono WAV bytes (the consumer asset).
    pub wav_bytes: Vec<u8>,
    /// Duration in milliseconds.
    pub duration_ms: f64,
    /// Sample rate in Hz.
    pub sample_rate_hz: u32,
}

/// The three cue WAVs, generated with the campaign seeds and
/// parameters (`campana.json` `audio.sounds`): jump preset,
/// coin preset, and the coin preset retuned as the victory
/// figure (523.25 → 1046.5 Hz, 600 ms).
pub type CueBank = [CueBankEntry; 3];

/// Campaign seeds (committed in `campana.json`).
pub const CUE_SEEDS: [(AudioCue, u64); 3] = [
    (AudioCue::Jump, 5691),
    (AudioCue::Pickup, 5692),
    (AudioCue::Victory, 5693),
];

/// Generate the default cue bank. Render failures are
/// impossible for these committed parameters; a failure is a
/// programming error, surfaced by panic with the cue named
/// rather than a WAV-less cue silently shipped.
pub fn default_cue_bank() -> CueBank {
    let render = |cue: AudioCue, seed: u64| {
        let mut params = match cue {
            AudioCue::Jump => AudioPreset::Jump.params(),
            AudioCue::Pickup => AudioPreset::Coin.params(),
            AudioCue::Victory => {
                let mut p = AudioPreset::Coin.params();
                p.base_frequency_hz = 523.25;
                p.end_frequency_hz = 1046.5;
                p.duration_ms = 600;
                p
            }
        };
        params.seed = Some(seed);
        let sound = render_audio(&params)
            .unwrap_or_else(|e| panic!("cue {} parameters must render: {e}", cue.slug()));
        let duration_ms = sound.duration_ms();
        CueBankEntry {
            asset_ref: cue.asset_ref(),
            wav_bytes: sound.wav_bytes,
            duration_ms,
            sample_rate_hz: params.sample_rate_hz,
        }
    };
    [
        render(AudioCue::Jump, 5691),
        render(AudioCue::Pickup, 5692),
        render(AudioCue::Victory, 5693),
    ]
}

/// Outcome of one [`AudioCueBus::fire`] call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueFire {
    /// Recorded for audible playback (device available).
    PlayedAudible,
    /// Recorded silent (no audio device); the game continues.
    RecordedSilent,
    /// Same event id already fired: ignored, one shot per event.
    DuplicateIgnored,
}

/// One fired cue in the bus log.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayedCue {
    /// Which cue fired.
    pub cue: AudioCue,
    /// Caller-supplied unique event id (dedupe key).
    pub event_id: String,
    /// Package WAV reference a consumer must spawn.
    pub asset_ref: String,
    /// True when an audio device backs this playback.
    pub audible: bool,
    /// Game tick at firing time.
    pub tick: u64,
}

/// Fires gameplay cues exactly once per event into a bank,
/// with or without an output device. The bus owns no Bevy
/// audio types: the windowed Player spawns `AudioPlayer`s from
/// [`PlayedCue::asset_ref`] for audible entries; tests do the
/// same against a real `AudioPlugin`.
#[derive(Debug)]
pub struct AudioCueBus {
    device_available: bool,
    bank: CueBank,
    played: Vec<PlayedCue>,
    warnings: Vec<String>,
    fired_event_ids: HashSet<String>,
}

impl AudioCueBus {
    /// A bus over a cue bank. `device_available` is supplied by
    /// the host (the windowed binary knows whether its audio
    /// backend opened a device; headless runs pass `false`).
    pub fn new(bank: CueBank, device_available: bool) -> Self {
        Self {
            device_available,
            bank,
            played: Vec::new(),
            warnings: Vec::new(),
            fired_event_ids: HashSet::new(),
        }
    }

    /// The game stays playable in both modes; silence only
    /// changes audibility, never control flow.
    pub fn is_playable(&self) -> bool {
        true
    }

    /// Whether an output device backs playback.
    pub fn device_available(&self) -> bool {
        self.device_available
    }

    /// Bank entry for a cue (the WAV asset to spawn).
    pub fn entry(&self, cue: AudioCue) -> &CueBankEntry {
        &self.bank[AudioCue::ALL
            .iter()
            .position(|c| *c == cue)
            .expect("cue in ALL")]
    }

    /// Every fired cue, in firing order.
    pub fn played(&self) -> &[PlayedCue] {
        &self.played
    }

    /// Actionable warnings (silent-mode notice), deduplicated.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Fire `cue` for event `event_id` at `tick`. The same
    /// event id never fires twice; a repeated call is reported
    /// as [`CueFire::DuplicateIgnored`] and records nothing.
    /// Without a device the cue is still recorded (silent) and
    /// a single warning explains the mode.
    pub fn fire(&mut self, cue: AudioCue, event_id: &str, tick: u64) -> CueFire {
        if !self.fired_event_ids.insert(event_id.to_string()) {
            return CueFire::DuplicateIgnored;
        }
        let audible = self.device_available;
        if !audible {
            let warning = format!(
                "no audio device: cue '{}' ({}) recorded silent at tick {tick}; \
                 gameplay continues (audible playback {}).",
                cue.slug(),
                cue.asset_ref(),
                AUDIO_LISTENING_STATUS
            );
            if !self.warnings.contains(&warning) {
                self.warnings.push(warning);
            }
        }
        self.played.push(PlayedCue {
            cue,
            event_id: event_id.to_string(),
            asset_ref: cue.asset_ref(),
            audible,
            tick,
        });
        if audible {
            CueFire::PlayedAudible
        } else {
            CueFire::RecordedSilent
        }
    }
}

/// One tick of match observation, as the Player's drivers
/// already see it (jump edge, score, outcome). Pure input:
/// deriving cues from it never feeds back into the match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchObservation {
    /// Jump input rose this tick.
    pub jump_rising_edge: bool,
    /// Score before/after this tick.
    pub score_before: u32,
    /// Score after this tick.
    pub score_after: u32,
    /// Outcome was win before this tick.
    pub was_win: bool,
    /// Outcome is win after this tick.
    pub is_win: bool,
}

/// Cues a match transition must fire, in firing order: jump,
/// one pickup per collected unit, then victory on the win
/// transition. Each cue pairs with the observer's event id.
pub fn cues_for_transition(observation: MatchObservation) -> Vec<AudioCue> {
    let mut cues = Vec::new();
    if observation.jump_rising_edge {
        cues.push(AudioCue::Jump);
    }
    for _ in observation.score_before..observation.score_after {
        cues.push(AudioCue::Pickup);
    }
    if observation.is_win && !observation.was_win {
        cues.push(AudioCue::Victory);
    }
    cues
}

/// Reference/license verification over a transferred package
/// folder (the TASK-580 layout: launcher, `player`, `data/…`,
/// `LICENSES.txt`).
#[derive(Debug, Clone, PartialEq)]
pub struct PackageRefReport {
    /// References checked.
    pub checked: usize,
    /// References absent from the package (or unsafe paths).
    pub missing: Vec<String>,
    /// References not covered by the licence file, by basename.
    pub unlicensed: Vec<String>,
    /// `game.plan`-vocabulary diagnostics for every gap.
    pub diagnostics: Vec<PlanDiagnostic>,
    /// Licence file used, when found.
    pub license_file: Option<String>,
}

impl PackageRefReport {
    /// True when every reference ships and is licence-covered.
    pub fn is_ok(&self) -> bool {
        self.missing.is_empty() && self.unlicensed.is_empty()
    }
}

/// Verify `references` (package-relative store paths) exist
/// under `package_root` and that `license_rel` covers each one
/// by file basename. Unsafe references (absolute, `..`) are
/// reported missing rather than followed outside the package.
pub fn verify_package(
    package_root: &Path,
    references: &[String],
    license_rel: &str,
) -> PackageRefReport {
    let mut missing = Vec::new();
    let mut diagnostics = Vec::new();
    for reference in references {
        let unsafe_path =
            Path::new(reference).is_absolute() || reference.split('/').any(|part| part == "..");
        if unsafe_path || !package_root.join(reference).is_file() {
            missing.push(reference.clone());
            diagnostics.push(diagnostic(
                PlanDiagnosticKind::MissingFile,
                None,
                Some(reference.clone()),
                format!("reference '{reference}' is not inside the transferred package"),
                "ship the referenced file inside the package folder (see collect_files in game_build) or remove the reference"
                    .to_string(),
            ));
        }
    }

    let license_path = package_root.join(license_rel);
    let license_text = std::fs::read_to_string(&license_path).ok();
    let mut unlicensed = Vec::new();
    if let Some(text) = &license_text {
        for reference in references {
            let basename = reference.rsplit('/').next().unwrap_or(reference);
            if !text.contains(basename) {
                unlicensed.push(reference.clone());
                diagnostics.push(diagnostic(
                    PlanDiagnosticKind::MissingFile,
                    Some(license_rel.to_string()),
                    Some(reference.clone()),
                    format!(
                        "licence file '{license_rel}' does not cover referenced file '{basename}'"
                    ),
                    format!("list '{basename}' (and its licence) in {license_rel}"),
                ));
            }
        }
    } else {
        for reference in references {
            unlicensed.push(reference.clone());
        }
        diagnostics.push(diagnostic(
            PlanDiagnosticKind::MissingFile,
            None,
            Some(license_rel.to_string()),
            format!("licence file '{license_rel}' is missing from the transferred package"),
            format!(
                "include {license_rel} covering every referenced file (game_build writes it from the template + project licences)"
            ),
        ));
    }

    PackageRefReport {
        checked: references.len(),
        missing,
        unlicensed,
        diagnostics,
        license_file: license_text.map(|_| license_rel.to_string()),
    }
}
