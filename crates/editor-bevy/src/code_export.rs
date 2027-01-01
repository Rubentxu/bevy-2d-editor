//! Rust code generation from a SceneDocument.
//!
//! Produces runnable Bevy 0.20.1 Rust source code that recreates the scene
//! via `Commands::spawn`. The output is a single `.rs` file with:
//! - `use bevy::prelude::*;` (plus `bevy::sprite::Anchor` when a sprite
//!   is present, since `Anchor` is not in the prelude in 0.20.1)
//! - User-defined structs (one per `game.*` schema with `exports_to_bevy = true`)
//! - `ScenePlugin` + `spawn_scene` function
//!
//! Built-in mapping mirrors `dynamic_scene.rs`:
//! | Editor schema | Bevy component |
//! |---|---|
//! | `editor.Name` | `Name(String)` |
//! | `editor.Transform2D` | `Transform { translation, rotation, scale }` |
//! | `editor.Sprite2D` | `Sprite { image: asset_server.load(asset), color, custom_size }` + `Anchor(Vec2)` |
//! | `editor.Visible` / `editor.Locked` | (silently skipped, editorial only) |
//!
//! ## Supported subset and warnings (TASK-61 + TASK-62)
//!
//! Everything outside the mapping above is reported in
//! [`CodeGenResult::warnings`] instead of being dropped silently:
//! unknown component types, `game.*` components without a schema (or
//! with `exports_to_bevy = false`), lossy `ComponentRef`/`Enum` fields
//! (emitted as `String`), nested non-`Vec2`/`Color` field values,
//! `editor.Sprite2D` with an empty asset path (color-only sprite) or an
//! unknown anchor (falls back to `Center`), orphan parents, scene
//! instances, and non-clip `extension_data` keys.
//!
//! TASK-62 extends the subset with the character-visual surface:
//!
//! - **Material presets** (`editor.Sprite2D` `material_preset` /
//!   `material_intensity` / `material_threshold` /
//!   `material_edge_width`, TASK-58): emitted as real
//!   `SpriteMaterial<S>` components backed by the *same* WESL shader
//!   sources the preview embeds (`src/shaders/sprite_flash.wesl` /
//!   `sprite_dissolve.wesl`, included verbatim below) and the same
//!   uniform lanes (`Vec4(intensity, 0, 0, 0)` /
//!   `Vec4(threshold, edge_width, 8.0, 0)`). The generated
//!   `PresetMaterialsPlugin` (added by `ScenePlugin` when a preset is
//!   present) registers those shaders plus the `SpriteMaterialPlugin`s,
//!   exactly like the preview's plugin registration. CPU mirror
//!   functions (`flash_mix_color`, `dissolve_fragment`, …) reproduce
//!   the shader math for consumers/tests without a GPU. An unsupported
//!   preset string, or a preset on a sprite with no image, warns and
//!   emits no material (the same diagnosis the preview records).
//! - **Animation clips** (scene-level `animation_clips`, TASK-59):
//!   emitted as data (`SpriteClip` statics in `CLIPS`) with frames,
//!   per-frame duration and loop flag, plus a playback system that
//!   advances `Sprite.rect`/image from `Time`. Entities bind a clip
//!   through their Sprite2D `clip` / `clip_auto_play` values (the same
//!   keys the preview parses). Invalid clips (`validate` failures),
//!   duplicates (first definition wins) and bindings to undefined
//!   clips warn and are skipped — never silently dropped.
//! - **Named marker events** (TASK-60): crossings during natural
//!   playback emit the generated `AnimationMarkerFired` message
//!   (`entity`, `clip`, `marker`) with the model's half-open
//!   `(prev, new]` semantics (one fire per lap when looping). The
//!   consumer observes named events; no `LogicGraph` is executed.
//!
//! Anything beyond this subset — arbitrary gameplay logic
//! (`editor.LogicBinding` / logic graphs), scene instances, other
//! `extension_data` — warns in `warnings`; the export never claims
//! full compatibility for what it did not emit.

use std::collections::HashSet;
use std::fmt::Write as FmtWrite;

use editor_model::animation_clip::{ANIMATION_CLIPS_KEY, AnimationClip};
use editor_model::sprite_material::{SpriteMaterialPreset, SpriteMaterialSpec};

use crate::document::{ComponentInstance, SceneDocument};
use crate::dynamic_scene::{ExportWarning, anchor_str_to_normalized_offset, is_known_anchor_str};
use crate::schema::{ComponentSchema, FieldType};

/// Preview preset shaders, included verbatim so the generated consumer
/// runs the identical WESL the editor preview runs (TASK-58). The
/// generated file carries these sources as string constants because a
/// single-file export cannot ship sibling `.wesl` assets.
const FLASH_SHADER_SOURCE: &str = include_str!("shaders/sprite_flash.wesl");
const DISSOLVE_SHADER_SOURCE: &str = include_str!("shaders/sprite_dissolve.wesl");

/// Stable UUID asset id for the generated Flash shader (registered by
/// the generated `PresetMaterialsPlugin`).
const FLASH_SHADER_UUID: u128 = 0xA076_1D64_78BD_642F;
/// Stable UUID asset id for the generated Dissolve shader.
const DISSOLVE_SHADER_UUID: u128 = 0xE703_7ED1_A0B4_28DB;

/// What the export decided to emit beyond the TASK-61 mapping. Computed
/// by a silent scan first so header imports, the plugin shell and the
/// spawn signature can be shaped before emission; warnings for the
/// same facts are recorded during emission.
#[derive(Debug, Default, Clone, Copy)]
struct ExportPlan {
    needs_flash: bool,
    needs_dissolve: bool,
    needs_animation: bool,
    needs_events: bool,
}

impl ExportPlan {
    fn needs_materials(&self) -> bool {
        self.needs_flash || self.needs_dissolve
    }
}

/// Parsed Sprite2D clip binding (`clip` / `clip_auto_play` values, the
/// same keys the preview parses), classified for diagnostics.
enum ClipBinding {
    /// No `clip` key: the sprite is not animated.
    None,
    /// Usable binding. `auto_play_malformed` records a non-bool
    /// `clip_auto_play` (defaults to true, mirroring the preview).
    Bound {
        name: String,
        auto_play: bool,
        auto_play_malformed: bool,
    },
    /// `clip` present but empty/blank.
    EmptyName,
    /// `clip` present but not a string.
    Malformed,
}

fn parse_clip_binding(values: &serde_json::Value) -> ClipBinding {
    let Some(raw) = values.get("clip") else {
        return ClipBinding::None;
    };
    let Some(text) = raw.as_str() else {
        return ClipBinding::Malformed;
    };
    let name = text.trim();
    if name.is_empty() {
        return ClipBinding::EmptyName;
    }
    let auto_play_raw = values.get("clip_auto_play");
    let auto_play = auto_play_raw.and_then(|v| v.as_bool()).unwrap_or(true);
    ClipBinding::Bound {
        name: name.to_string(),
        auto_play,
        auto_play_malformed: auto_play_raw.is_some_and(|v| v.as_bool().is_none()),
    }
}

/// Silent scan deciding the TASK-62 emission shape. A preset counts
/// only when it would actually be applied (supported preset on a
/// sprite with an image, mirroring the emission rules); a clip counts
/// only when a valid clip is bound.
fn compute_plan(scene: &SceneDocument, clips: &[AnimationClip]) -> ExportPlan {
    let mut plan = ExportPlan::default();
    for entity in &scene.entities {
        for component in &entity.components {
            if component.type_id != "editor.Sprite2D" {
                continue;
            }
            let asset = component
                .values
                .get("asset")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !asset.is_empty() {
                match SpriteMaterialSpec::from_values(&component.values).preset {
                    SpriteMaterialPreset::Flash => plan.needs_flash = true,
                    SpriteMaterialPreset::Dissolve => plan.needs_dissolve = true,
                    SpriteMaterialPreset::None => {}
                }
            }
            if let ClipBinding::Bound { name, .. } = parse_clip_binding(&component.values) {
                if let Some(clip) = clips.iter().find(|c| c.name == name) {
                    plan.needs_animation = true;
                    if !clip.markers.is_empty() {
                        plan.needs_events = true;
                    }
                }
            }
        }
    }
    plan
}

/// Wraps `source` in a Rust raw string literal, choosing enough `#`
/// delimiters that the terminator cannot appear inside the text.
fn raw_string_literal(source: &str) -> String {
    let mut hashes = String::new();
    while source.contains(&format!("\"{}", hashes)) {
        hashes.push('#');
    }
    format!("r{hashes}\"{source}\"{hashes}")
}

/// Result of Rust code generation.
#[derive(Debug, Clone)]
pub struct CodeGenResult {
    /// Complete Rust source file content.
    pub source: String,
    /// Non-fatal warnings encountered during codegen.
    pub warnings: Vec<ExportWarning>,
}

/// Returns the Rust type string for a given schema field type.
pub fn rust_type_for_field(field_type: &FieldType) -> &'static str {
    match field_type {
        FieldType::String => "String",
        FieldType::F32 => "f32",
        FieldType::Bool => "bool",
        FieldType::Vec2 => "Vec2",
        FieldType::Color => "Color",
        FieldType::Anchor => "String",
        FieldType::AssetReference => "String",
        // Hito 4 Order 7: ComponentRef and Enum are surfaced as `String` for
        // now; deeper Rust codegen for typed enums / cross-component refs
        // is deferred to a future Hito (requires type-system work).
        FieldType::ComponentRef(_) => "String",
        FieldType::Enum { .. } => "String",
    }
}

/// Converts a type_id to a valid Rust struct name.
///
/// - Strips leading `game.` namespace prefix
/// - PascalCase the remainder (noop if already PascalCase)
/// - If the result starts with a digit, prefixes with underscore
fn struct_name_for_type_id(type_id: &str) -> String {
    let stripped = type_id.strip_prefix("game.").unwrap_or(type_id);
    let pascal = to_pascal_case(stripped);
    if pascal
        .chars()
        .next()
        .map(|c| c.is_ascii_digit())
        .unwrap_or(false)
    {
        format!("_{}", pascal)
    } else {
        pascal
    }
}

/// Converts a `snake_case` or `SCREAMING_SNAKE` string to PascalCase.
///
/// Splits by underscore, capitalizes each segment's first letter, and lowercases
/// the rest. Single-word PascalCase (`PlayerHealth`) and acronyms (`IOStream`)
/// that contain uppercase beyond the first letter are preserved as-is.
///
/// Examples:
/// - `player_health` → `PlayerHealth`
/// - `PlayerHealth` → `PlayerHealth` (preserved)
/// - `PLAYER_HEALTH` → `PlayerHealth` (each segment re-joined then capitalized)
/// - `IOStream` → `IOStream` (preserved)
fn to_pascal_case(s: &str) -> String {
    let pascal: String = s
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            let first = chars.next().map(|c| c.to_ascii_uppercase()).unwrap_or(' ');
            format!("{}{}", first, chars.as_str().to_lowercase())
        })
        .collect::<Vec<_>>()
        .join("_");

    // If the result has no underscores, it was a single word — capitalize first,
    // lowercase the rest (standard PascalCase: `PlayerHealth` not `Playerhealth`).
    if !pascal.contains('_') {
        let mut chars = pascal.chars();
        let first = chars.next().unwrap_or(' ').to_ascii_uppercase();
        format!("{}{}", first, chars.as_str().to_lowercase())
    } else {
        // Multi-word (snake/screaming-snake): split again, capitalize each
        pascal
            .split('_')
            .map(|word| {
                let mut chars = word.chars();
                let first = chars.next().map(|c| c.to_ascii_uppercase()).unwrap_or(' ');
                format!("{}{}", first, chars.as_str())
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// Formats an `f32` as a Rust float literal.
///
/// `Display` for `120.0_f32` prints `120`, and a bare integer literal
/// does not type as `f32` in glam constructor calls (TASK-61: the
/// previously generated `scene.rs` never compiled). Always emit a
/// decimal point so the literal is unambiguously a float.
fn fmt_f32(v: f32) -> String {
    let s = format!("{}", v);
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{}.0", s)
    }
}

/// Escapes a string for inclusion inside a Rust string literal.
fn escape_rust_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

/// Emits the file header comment block and `use` statements.
///
/// `needs_anchor` adds `use bevy::sprite::Anchor;` (not in the Bevy
/// 0.20.1 prelude) when any `editor.Sprite2D` component is emitted.
fn emit_header(out: &mut String, needs_anchor: bool, needs_materials: bool) {
    writeln!(
        out,
        "// ═══════════════════════════════════════════════════════════════════════════"
    )
    .unwrap();
    writeln!(
        out,
        "// ⚠️  AUTO-GENERATED — edits will be lost on next export"
    );
    writeln!(out, "// Bevy 0.20.1 | Generated by Bevy 2D Editor");
    writeln!(
        out,
        "// ═══════════════════════════════════════════════════════════════════════════"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "use bevy::prelude::*;");
    if needs_anchor {
        let _ = writeln!(out, "use bevy::sprite::Anchor;");
    }
    if needs_materials {
        let _ = writeln!(out, "use bevy::asset::Asset;");
        let _ = writeln!(out, "use bevy::asset::uuid::Uuid;");
        let _ = writeln!(out, "use bevy::asset::AssetId;");
        let _ = writeln!(out, "use bevy::reflect::TypePath;");
        let _ = writeln!(out, "use bevy::render::render_resource::AsBindGroup;");
        let _ = writeln!(out, "use bevy::shader::{{Shader, ShaderRef}};");
        let _ = writeln!(
            out,
            "use bevy::sprite_render::{{MaterialExtension2d, SpriteMaterial, SpriteMaterialPlugin}};"
        );
    }
    let _ = writeln!(out);
}

/// Emits user-defined structs for every `game.*` schema with `exports_to_bevy = true`.
fn emit_user_structs(out: &mut String, _scene: &SceneDocument, schemas: &[ComponentSchema]) {
    let mut user_schemas: Vec<&ComponentSchema> = schemas
        .iter()
        .filter(|s| s.type_id.starts_with("game.") && s.exports_to_bevy)
        .collect();
    user_schemas.sort_by(|a, b| a.type_id.cmp(&b.type_id));

    if user_schemas.is_empty() {
        return;
    }

    let _ = writeln!(
        out,
        "// ─── User-defined component structs ───────────────────────────────────────────"
    );
    for schema in &user_schemas {
        let name = struct_name_for_type_id(&schema.type_id);
        let _ = writeln!(out, "#[derive(Component)]");
        let _ = writeln!(out, "pub struct {} {{", name);
        for field in &schema.fields {
            let ty = rust_type_for_field(&field.field_type);
            let _ = writeln!(out, "    pub {}: {},", field.name, ty);
        }
        let _ = writeln!(out, "}}");
        let _ = writeln!(out);
    }
}

/// Emits the clip data types and the `CLIPS` table (TASK-62). The
/// `frame_index_at` / `is_finished` / `marker_crossings` semantics are
/// a faithful port of `editor_model::animation_clip::AnimationClip`.
fn emit_clip_types(out: &mut String, clips: &[AnimationClip]) {
    let _ = writeln!(
        out,
        "// ─── Animation clips (TASK-62) ────────────────────────────────────────────────"
    );
    let _ = writeln!(out, "#[derive(Clone, Copy, Debug, PartialEq, Eq)]");
    let _ = writeln!(out, "pub struct ClipFrame {{");
    let _ = writeln!(out, "    pub x: u32,");
    let _ = writeln!(out, "    pub y: u32,");
    let _ = writeln!(out, "    pub w: u32,");
    let _ = writeln!(out, "    pub h: u32,");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out, "#[derive(Clone, Copy, Debug, PartialEq, Eq)]");
    let _ = writeln!(out, "pub struct ClipMarker {{");
    let _ = writeln!(out, "    pub name: &'static str,");
    let _ = writeln!(out, "    pub elapsed_ms: u32,");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out, "#[derive(Clone, Copy, Debug)]");
    let _ = writeln!(out, "pub struct SpriteClip {{");
    let _ = writeln!(out, "    pub name: &'static str,");
    let _ = writeln!(out, "    pub atlas: &'static str,");
    let _ = writeln!(out, "    pub frames: &'static [ClipFrame],");
    let _ = writeln!(out, "    pub frame_duration_ms: u32,");
    let _ = writeln!(out, "    pub looping: bool,");
    let _ = writeln!(out, "    pub markers: &'static [ClipMarker],");
    // TASK-822/E3-01: per-frame exposures port (empty = uniform).
    let _ = writeln!(out, "    pub frame_durations_ms: &'static [u32],");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out, "impl SpriteClip {{");
    let _ = writeln!(
        out,
        "    pub fn frame_duration_at(&self, index: usize) -> u32 {{ self.frame_durations_ms.get(index).copied().unwrap_or(self.frame_duration_ms) }}"
    );
    let _ = writeln!(out, "    pub fn cycle_duration_ms(&self) -> u64 {{");
    let _ = writeln!(
        out,
        "        (0..self.frames.len()).map(|i| u64::from(self.frame_duration_at(i))).sum()"
    );
    let _ = writeln!(out, "    }}");
    let _ = writeln!(
        out,
        "    pub fn frame_index_at(&self, elapsed_ms: u64) -> Option<usize> {{"
    );
    let _ = writeln!(out, "        if self.frames.is_empty() {{ return None; }}");
    let _ = writeln!(out, "        let cycle_ms = self.cycle_duration_ms();");
    let _ = writeln!(out, "        if cycle_ms == 0 {{ return Some(0); }}");
    let _ = writeln!(
        out,
        "        let t = if self.looping {{ elapsed_ms % cycle_ms }} else {{ elapsed_ms.min(cycle_ms - 1) }};"
    );
    let _ = writeln!(out, "        let mut start = 0u64;");
    let _ = writeln!(
        out,
        "        for i in 0..self.frames.len() {{ let end = start + u64::from(self.frame_duration_at(i)); if t < end {{ return Some(i); }} start = end; }}"
    );
    let _ = writeln!(out, "        Some(self.frames.len() - 1)");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(
        out,
        "    pub fn is_finished(&self, elapsed_ms: u64) -> bool {{"
    );
    let _ = writeln!(
        out,
        "        if self.looping || self.frames.is_empty() {{ return false; }}"
    );
    let _ = writeln!(
        out,
        "        let cycle_ms = self.cycle_duration_ms(); cycle_ms > 0 && elapsed_ms >= cycle_ms"
    );
    let _ = writeln!(out, "    }}");
    let _ = writeln!(
        out,
        "    pub fn frame_rect(&self, index: usize) -> Option<Rect> {{"
    );
    let _ = writeln!(
        out,
        "        self.frames.get(index).map(|f| Rect::new(f.x as f32, f.y as f32, (f.x + f.w) as f32, (f.y + f.h) as f32))"
    );
    let _ = writeln!(out, "    }}");
    let _ = writeln!(
        out,
        "    pub fn marker_crossings(&self, prev_ms: u64, new_ms: u64) -> Vec<&'static str> {{"
    );
    let _ = writeln!(
        out,
        "        if new_ms <= prev_ms || self.markers.is_empty() {{ return Vec::new(); }}"
    );
    let _ = writeln!(out, "        let cycle_ms = self.cycle_duration_ms();");
    let _ = writeln!(out, "        if cycle_ms == 0 {{ return Vec::new(); }}");
    let _ = writeln!(
        out,
        "        let mut events: Vec<(u64, &'static str)> = Vec::new();"
    );
    let _ = writeln!(out, "        for marker in self.markers {{");
    let _ = writeln!(out, "            let at = u64::from(marker.elapsed_ms);");
    let _ = writeln!(out, "            if self.looping {{");
    let _ = writeln!(
        out,
        "                let mut t = if at > prev_ms {{ at }} else {{ at + ((prev_ms - at) / cycle_ms + 1) * cycle_ms }};"
    );
    let _ = writeln!(
        out,
        "                while t <= new_ms {{ events.push((t, marker.name)); t += cycle_ms; }}"
    );
    let _ = writeln!(
        out,
        "            }} else if at > prev_ms && at <= new_ms {{"
    );
    let _ = writeln!(out, "                events.push((at, marker.name));");
    let _ = writeln!(out, "            }}");
    let _ = writeln!(out, "        }}");
    let _ = writeln!(
        out,
        "        events.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));"
    );
    let _ = writeln!(
        out,
        "        events.into_iter().map(|(_, name)| name).collect()"
    );
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out, "pub static CLIPS: &[SpriteClip] = &[");
    for clip in clips {
        let frames: Vec<String> = clip
            .frames
            .iter()
            .map(|f| {
                format!(
                    "ClipFrame {{ x: {}, y: {}, w: {}, h: {} }}",
                    f.x, f.y, f.w, f.h
                )
            })
            .collect();
        let markers: Vec<String> = clip
            .markers
            .iter()
            .map(|m| {
                format!(
                    "ClipMarker {{ name: \"{}\", elapsed_ms: {} }}",
                    escape_rust_str(&m.name),
                    m.elapsed_ms
                )
            })
            .collect();
        // TASK-822/E3-01: authored per-frame exposures export as-is;
        // legacy uniform clips export the empty list (uniform fallback).
        let durations: Vec<String> = if clip.has_variable_durations() {
            clip.frame_durations_ms
                .iter()
                .map(|d| d.to_string())
                .collect()
        } else {
            Vec::new()
        };
        let _ = writeln!(
            out,
            "    SpriteClip {{ name: \"{}\", atlas: \"{}\", frames: &[{}], frame_duration_ms: {}, looping: {}, markers: &[{}], frame_durations_ms: &[{}] }},",
            escape_rust_str(&clip.name),
            escape_rust_str(&clip.atlas),
            frames.join(", "),
            clip.frame_duration_ms,
            clip.loop_,
            markers.join(", "),
            durations.join(", "),
        );
    }
    let _ = writeln!(out, "];");
    let _ = writeln!(
        out,
        "pub fn find_clip(name: &str) -> Option<&'static SpriteClip> {{"
    );
    let _ = writeln!(out, "    CLIPS.iter().find(|c| c.name == name)");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
}

/// Emits the playback components, marker message and advance system.
fn emit_animation_system(out: &mut String, needs_events: bool) {
    let _ = writeln!(
        out,
        "// ─── Animation playback (TASK-62) ─────────────────────────────────────────────"
    );
    let _ = writeln!(out, "#[derive(Component)]");
    let _ = writeln!(out, "pub struct SpriteAnimation {{");
    let _ = writeln!(out, "    pub clip: &'static str,");
    let _ = writeln!(out, "    pub atlas_image: Handle<Image>,");
    let _ = writeln!(out, "    pub has_atlas: bool,");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out, "#[derive(Component, Clone, Debug)]");
    let _ = writeln!(out, "pub struct AnimationPlayback {{");
    let _ = writeln!(out, "    pub elapsed_ms: f64,");
    let _ = writeln!(out, "    pub playing: bool,");
    let _ = writeln!(out, "    pub finished: bool,");
    let _ = writeln!(out, "    pub frame_index: Option<usize>,");
    let _ = writeln!(out, "    pub marker_fires: u64,");
    let _ = writeln!(out, "    pub last_marker: Option<String>,");
    let _ = writeln!(out, "}}");
    if needs_events {
        let _ = writeln!(out, "#[derive(Message, Clone, Debug)]");
        let _ = writeln!(out, "pub struct AnimationMarkerFired {{");
        let _ = writeln!(out, "    pub entity: Entity,");
        let _ = writeln!(out, "    pub clip: String,");
        let _ = writeln!(out, "    pub marker: String,");
        let _ = writeln!(out, "}}");
    }
    let _ = writeln!(out, "pub fn advance_animations(");
    let _ = writeln!(out, "    time: Res<Time>,");
    if needs_events {
        let _ = writeln!(out, "    mut events: MessageWriter<AnimationMarkerFired>,");
    }
    let _ = writeln!(
        out,
        "    mut query: Query<(Entity, &SpriteAnimation, &mut AnimationPlayback, &mut Sprite)>,"
    );
    let _ = writeln!(out, ") {{");
    let _ = writeln!(out, "    let delta_ms = time.delta_secs_f64() * 1000.0;");
    let _ = writeln!(
        out,
        "    for (entity, binding, mut playback, mut sprite) in query.iter_mut() {{"
    );
    let _ = writeln!(
        out,
        "        let Some(clip) = find_clip(binding.clip) else {{ continue; }};"
    );
    let _ = writeln!(out, "        if playback.playing && !playback.finished {{");
    let _ = writeln!(out, "            let prev_ms = playback.elapsed_ms as u64;");
    let _ = writeln!(out, "            playback.elapsed_ms += delta_ms;");
    let _ = writeln!(out, "            let new_ms = playback.elapsed_ms as u64;");
    if needs_events {
        let _ = writeln!(
            out,
            "            for marker in clip.marker_crossings(prev_ms, new_ms) {{"
        );
        let _ = writeln!(out, "                playback.marker_fires += 1;");
        let _ = writeln!(
            out,
            "                playback.last_marker = Some(marker.to_string());"
        );
        let _ = writeln!(
            out,
            "                events.write(AnimationMarkerFired {{ entity, clip: clip.name.to_string(), marker: marker.to_string() }});"
        );
        let _ = writeln!(out, "            }}");
    }
    let _ = writeln!(
        out,
        "            if clip.is_finished(new_ms) {{ playback.finished = true; playback.playing = false; }}"
    );
    let _ = writeln!(out, "        }}");
    let _ = writeln!(
        out,
        "        if playback.frame_index.is_none() && !playback.playing && playback.elapsed_ms == 0.0 {{ continue; }}"
    );
    let _ = writeln!(
        out,
        "        playback.frame_index = clip.frame_index_at(playback.elapsed_ms as u64);"
    );
    let _ = writeln!(out, "        if binding.has_atlas {{");
    let _ = writeln!(
        out,
        "            sprite.image = binding.atlas_image.clone();"
    );
    let _ = writeln!(out, "            sprite.custom_size = None;");
    let _ = writeln!(out, "        }}");
    let _ = writeln!(
        out,
        "        sprite.rect = playback.frame_index.and_then(|i| clip.frame_rect(i));"
    );
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
}

/// Emits the preset material structs, embedded shader sources, the
/// CPU mirror functions and `PresetMaterialsPlugin`. Uniform lanes and
/// shader sources are identical to the preview (TASK-58).
fn emit_materials(out: &mut String, plan: &ExportPlan) {
    let _ = writeln!(
        out,
        "// ─── Sprite material presets (TASK-62) ──────────────────────────────────────"
    );
    if plan.needs_flash {
        let _ = writeln!(
            out,
            "pub const FLASH_SHADER_SOURCE: &str = {};",
            raw_string_literal(FLASH_SHADER_SOURCE.trim_end())
        );
        let _ = writeln!(out, "#[derive(AsBindGroup, Asset, TypePath, Clone, Debug)]");
        let _ = writeln!(out, "pub struct SpriteFlashMaterial {{");
        let _ = writeln!(out, "    #[uniform(20)]");
        let _ = writeln!(out, "    pub params: Vec4,");
        let _ = writeln!(out, "}}");
        let _ = writeln!(out, "impl MaterialExtension2d for SpriteFlashMaterial {{");
        let _ = writeln!(out, "    fn fragment_shader() -> Option<ShaderRef> {{");
        let _ = writeln!(
            out,
            "        Some(ShaderRef::Handle(Handle::Uuid(Uuid::from_u128({}), std::marker::PhantomData)))",
            FLASH_SHADER_UUID
        );
        let _ = writeln!(out, "    }}");
        let _ = writeln!(out, "}}");
        let _ = writeln!(
            out,
            "/// CPU mirror of sprite_flash.wesl: mix the color toward white by `intensity`."
        );
        let _ = writeln!(
            out,
            "pub fn flash_mix_color(rgb: [f32; 3], intensity: f32) -> [f32; 3] {{"
        );
        let _ = writeln!(out, "    let t = intensity.clamp(0.0, 1.0);");
        let _ = writeln!(
            out,
            "    [rgb[0] + (1.0 - rgb[0]) * t, rgb[1] + (1.0 - rgb[1]) * t, rgb[2] + (1.0 - rgb[2]) * t]"
        );
        let _ = writeln!(out, "}}");
    }
    if plan.needs_dissolve {
        let _ = writeln!(
            out,
            "pub const DISSOLVE_SHADER_SOURCE: &str = {};",
            raw_string_literal(DISSOLVE_SHADER_SOURCE.trim_end())
        );
        let _ = writeln!(out, "#[derive(AsBindGroup, Asset, TypePath, Clone, Debug)]");
        let _ = writeln!(out, "pub struct SpriteDissolveMaterial {{");
        let _ = writeln!(out, "    #[uniform(20)]");
        let _ = writeln!(out, "    pub params: Vec4,");
        let _ = writeln!(out, "}}");
        let _ = writeln!(
            out,
            "impl MaterialExtension2d for SpriteDissolveMaterial {{"
        );
        let _ = writeln!(out, "    fn fragment_shader() -> Option<ShaderRef> {{");
        let _ = writeln!(
            out,
            "        Some(ShaderRef::Handle(Handle::Uuid(Uuid::from_u128({}), std::marker::PhantomData)))",
            DISSOLVE_SHADER_UUID
        );
        let _ = writeln!(out, "    }}");
        let _ = writeln!(out, "}}");
        let _ = writeln!(
            out,
            "/// CPU mirror of sprite_dissolve.wesl (noise scale 8.0, as in the preview)."
        );
        let _ = writeln!(out, "#[derive(Clone, Copy, Debug, PartialEq, Eq)]");
        let _ = writeln!(out, "pub enum DissolveFragment {{ Discard, Edge, Keep }}");
        let _ = writeln!(out, "pub fn dissolve_hash21(p: Vec2) -> f32 {{");
        let _ = writeln!(
            out,
            "    let mut q = (p * Vec2::new(123.34, 456.21)).fract();"
        );
        let _ = writeln!(out, "    q += q.dot(q + Vec2::splat(45.32));");
        let _ = writeln!(out, "    (q.x * q.y).fract()");
        let _ = writeln!(out, "}}");
        let _ = writeln!(out, "pub fn dissolve_value_noise(p: Vec2) -> f32 {{");
        let _ = writeln!(out, "    let i = p.floor();");
        let _ = writeln!(out, "    let f = p.fract();");
        let _ = writeln!(out, "    let u = f * f * (3.0 - 2.0 * f);");
        let _ = writeln!(out, "    let a = dissolve_hash21(i);");
        let _ = writeln!(out, "    let b = dissolve_hash21(i + Vec2::new(1.0, 0.0));");
        let _ = writeln!(out, "    let c = dissolve_hash21(i + Vec2::new(0.0, 1.0));");
        let _ = writeln!(out, "    let d = dissolve_hash21(i + Vec2::new(1.0, 1.0));");
        let _ = writeln!(out, "    let x0 = a + (b - a) * u.x;");
        let _ = writeln!(out, "    let x1 = c + (d - c) * u.x;");
        let _ = writeln!(out, "    x0 + (x1 - x0) * u.y");
        let _ = writeln!(out, "}}");
        let _ = writeln!(
            out,
            "pub fn dissolve_edge_color() -> [f32; 3] {{ [1.0, 0.55, 0.1] }}"
        );
        let _ = writeln!(
            out,
            "pub fn dissolve_fragment(uv: Vec2, threshold: f32, edge_width: f32) -> DissolveFragment {{"
        );
        let _ = writeln!(out, "    let threshold = threshold.clamp(0.0, 1.0);");
        let _ = writeln!(out, "    let edge_width = edge_width.clamp(0.0, 1.0);");
        let _ = writeln!(out, "    let noise = dissolve_value_noise(uv * 8.0);");
        let _ = writeln!(
            out,
            "    if noise < threshold {{ DissolveFragment::Discard }} else if noise < threshold + edge_width {{ DissolveFragment::Edge }} else {{ DissolveFragment::Keep }}"
        );
        let _ = writeln!(out, "}}");
    }
    let _ = writeln!(out, "pub struct PresetMaterialsPlugin;");
    let _ = writeln!(out, "impl Plugin for PresetMaterialsPlugin {{");
    let _ = writeln!(out, "    fn build(&self, app: &mut App) {{");
    let _ = writeln!(out, "        app.init_asset::<Shader>();");
    if plan.needs_flash {
        let _ = writeln!(
            out,
            "        let _ = app.world_mut().resource_mut::<Assets<Shader>>().insert(AssetId::Uuid {{ uuid: Uuid::from_u128({}) }}, Shader::from_wesl(FLASH_SHADER_SOURCE, \"generated/sprite_flash.wesl\"));",
            FLASH_SHADER_UUID
        );
        let _ = writeln!(
            out,
            "        app.add_plugins(SpriteMaterialPlugin::<SpriteFlashMaterial>::default());"
        );
    }
    if plan.needs_dissolve {
        let _ = writeln!(
            out,
            "        let _ = app.world_mut().resource_mut::<Assets<Shader>>().insert(AssetId::Uuid {{ uuid: Uuid::from_u128({}) }}, Shader::from_wesl(DISSOLVE_SHADER_SOURCE, \"generated/sprite_dissolve.wesl\"));",
            DISSOLVE_SHADER_UUID
        );
        let _ = writeln!(
            out,
            "        app.add_plugins(SpriteMaterialPlugin::<SpriteDissolveMaterial>::default());"
        );
    }
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
}

/// Emits the `ScenePlugin` struct and its `Plugin` implementation.
fn emit_plugin_shell(out: &mut String, plan: &ExportPlan) {
    let _ = writeln!(
        out,
        "// ─── Plugin ───────────────────────────────────────────────────────────────────"
    );
    let _ = writeln!(out, "pub struct ScenePlugin;");
    let _ = writeln!(out);
    let _ = writeln!(out, "impl Plugin for ScenePlugin {{");
    let _ = writeln!(out, "    fn build(&self, app: &mut App) {{");
    let _ = writeln!(out, "        app.add_systems(Startup, spawn_scene);");
    if plan.needs_animation {
        let _ = writeln!(out, "        app.add_systems(Update, advance_animations);");
    }
    if plan.needs_events {
        let _ = writeln!(out, "        app.add_message::<AnimationMarkerFired>();");
    }
    if plan.needs_materials() {
        let _ = writeln!(out, "        app.add_plugins(PresetMaterialsPlugin);");
    }
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
}

fn warn(
    warnings: &mut Vec<ExportWarning>,
    entity_id: Option<&str>,
    component_type_id: Option<&str>,
    message: String,
) {
    warnings.push(ExportWarning {
        entity_stable_id: entity_id.map(str::to_string),
        component_type_id: component_type_id.map(crate::schema::ComponentTypeId::new),
        message,
    });
}

/// Emits the `spawn_scene` function body.
///
/// The system takes `Res<AssetServer>` so `editor.Sprite2D` images are
/// loaded for real (`asset_server.load(...)`) instead of being dropped.
fn emit_spawn_scene(
    out: &mut String,
    scene: &SceneDocument,
    schemas: &[ComponentSchema],
    clips: &[AnimationClip],
    plan: &ExportPlan,
    warnings: &mut Vec<ExportWarning>,
) {
    let _ = writeln!(
        out,
        "// ─── Scene spawner ─────────────────────────────────────────────────────────────"
    );
    let mut signature =
        "pub fn spawn_scene(mut commands: Commands, asset_server: Res<AssetServer>".to_string();
    if plan.needs_flash {
        signature.push_str(", mut flash_materials: Option<ResMut<Assets<SpriteFlashMaterial>>>");
    }
    if plan.needs_dissolve {
        signature
            .push_str(", mut dissolve_materials: Option<ResMut<Assets<SpriteDissolveMaterial>>>");
    }
    signature.push_str(") {");
    let _ = writeln!(out, "{}", signature);
    let _ = writeln!(
        out,
        "    let mut ids: std::collections::HashMap<String, Entity> = std::collections::HashMap::new();"
    );
    let _ = writeln!(out);

    for entity in &scene.entities {
        let stable_id = entity.id.as_str();
        let _ = writeln!(out, "    // Entity: {} ({})", entity.name, stable_id);
        let _ = writeln!(out, "    let id = commands.spawn(").unwrap();
        let _ = writeln!(
            out,
            "        (Name::new(\"{}\"),),",
            escape_rust_str(&entity.name)
        )
        .unwrap();
        let _ = writeln!(out, "    ).id();").unwrap();
        let _ = writeln!(
            out,
            "    ids.insert(\"{}\".to_string(), id);",
            escape_rust_str(stable_id)
        )
        .unwrap();
        let _ = writeln!(out);

        // Built-in components
        for component in &entity.components {
            match component.type_id.as_str() {
                "editor.Name" => {
                    // Already emitted as Name::new above; skip duplicate
                }
                "editor.Transform2D" => {
                    let t = &component.values;
                    let tx = t
                        .get("translation")
                        .and_then(|v| v.get("x"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0) as f32;
                    let ty = t
                        .get("translation")
                        .and_then(|v| v.get("y"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0) as f32;
                    let rot = t.get("rotation").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    let sx = t
                        .get("scale")
                        .and_then(|v| v.get("x"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(1.0) as f32;
                    let sy = t
                        .get("scale")
                        .and_then(|v| v.get("y"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(1.0) as f32;
                    writeln!(
                        out,
                        "    commands.entity(id).insert(Transform::from_translation(Vec3::new({}, {}, 0.0)).with_rotation(Quat::from_rotation_z({})).with_scale(Vec3::new({}, {}, 1.0)));",
                        fmt_f32(tx),
                        fmt_f32(ty),
                        fmt_f32(rot),
                        fmt_f32(sx),
                        fmt_f32(sy)
                    )
                    .unwrap();
                }
                "editor.Sprite2D" => {
                    let color_val = component.values.get("color");
                    let chan =
                        |key: &str| color_val.and_then(|v| v.get(key)).and_then(|v| v.as_f64());
                    let (r, g, b, a) = match (chan("r"), chan("g"), chan("b"), chan("a")) {
                        (Some(r), Some(g), Some(b), Some(a)) => {
                            (r as f32, g as f32, b as f32, a as f32)
                        }
                        _ => {
                            warn(
                                warnings,
                                Some(stable_id),
                                Some("editor.Sprite2D"),
                                format!(
                                    "Sprite2D color invalid or missing on entity {}; using white",
                                    stable_id
                                ),
                            );
                            (1.0, 1.0, 1.0, 1.0)
                        }
                    };
                    let asset = component
                        .values
                        .get("asset")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if asset.is_empty() {
                        warn(
                            warnings,
                            Some(stable_id),
                            Some("editor.Sprite2D"),
                            format!(
                                "Sprite2D on entity {} has empty asset path; \
                                 color-only sprite emitted without image",
                                stable_id
                            ),
                        );
                        let _ = writeln!(out, "    commands.entity(id).insert(Sprite {{ color: Color::srgba({}, {}, {}, {}), custom_size: Some(Vec2::splat(100.0)), ..default() }});", fmt_f32(r), fmt_f32(g), fmt_f32(b), fmt_f32(a)).unwrap();
                    } else {
                        let _ = writeln!(out, "    commands.entity(id).insert(Sprite {{ image: asset_server.load(\"{}\"), color: Color::srgba({}, {}, {}, {}), custom_size: Some(Vec2::splat(100.0)), ..default() }});", escape_rust_str(asset), fmt_f32(r), fmt_f32(g), fmt_f32(b), fmt_f32(a)).unwrap();
                    }
                    let anchor_str = component
                        .values
                        .get("anchor")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Center");
                    if !is_known_anchor_str(anchor_str) {
                        warn(
                            warnings,
                            Some(stable_id),
                            Some("editor.Sprite2D"),
                            format!(
                                "Sprite2D anchor '{}' unknown on entity {}; using Center",
                                anchor_str, stable_id
                            ),
                        );
                    }
                    let (ax, ay) = anchor_str_to_normalized_offset(anchor_str);
                    let _ = writeln!(
                        out,
                        "    commands.entity(id).insert(Anchor(Vec2::new({}, {})));",
                        fmt_f32(ax),
                        fmt_f32(ay)
                    )
                    .unwrap();

                    // TASK-62: material preset (same diagnosis rules as
                    // the preview: unsupported string or missing image
                    // warns and emits no material).
                    let parsed_material = SpriteMaterialSpec::from_values_owned(&component.values);
                    if let Some(raw) = &parsed_material.unsupported_preset {
                        warn(
                            warnings,
                            Some(stable_id),
                            Some("editor.Sprite2D"),
                            format!(
                                "Sprite2D material preset '{}' on entity {} is unsupported \
                                 (supported: None, Flash, Dissolve); rendering without a material",
                                raw, stable_id
                            ),
                        );
                    } else {
                        match parsed_material.spec.preset {
                            SpriteMaterialPreset::None => {}
                            SpriteMaterialPreset::Flash => {
                                if asset.is_empty() {
                                    warn(
                                        warnings,
                                        Some(stable_id),
                                        Some("editor.Sprite2D"),
                                        format!(
                                            "Sprite2D Flash preset on entity {} requires a sprite \
                                             image but the asset path is empty; rendering without \
                                             a material",
                                            stable_id
                                        ),
                                    );
                                } else {
                                    let _ = writeln!(
                                        out,
                                        "    if let Some(materials) = flash_materials.as_deref_mut() {{"
                                    );
                                    let _ = writeln!(
                                        out,
                                        "        let handle = materials.add(SpriteFlashMaterial {{ params: Vec4::new({}, 0.0, 0.0, 0.0) }});",
                                        fmt_f32(parsed_material.spec.intensity)
                                    );
                                    let _ = writeln!(
                                        out,
                                        "        commands.entity(id).insert(SpriteMaterial(handle));"
                                    );
                                    let _ = writeln!(out, "    }}");
                                }
                            }
                            SpriteMaterialPreset::Dissolve => {
                                if asset.is_empty() {
                                    warn(
                                        warnings,
                                        Some(stable_id),
                                        Some("editor.Sprite2D"),
                                        format!(
                                            "Sprite2D Dissolve preset on entity {} requires a sprite \
                                             image but the asset path is empty; rendering without \
                                             a material",
                                            stable_id
                                        ),
                                    );
                                } else {
                                    let _ = writeln!(
                                        out,
                                        "    if let Some(materials) = dissolve_materials.as_deref_mut() {{"
                                    );
                                    let _ = writeln!(
                                        out,
                                        "        let handle = materials.add(SpriteDissolveMaterial {{ params: Vec4::new({}, {}, 8.0, 0.0) }});",
                                        fmt_f32(parsed_material.spec.threshold),
                                        fmt_f32(parsed_material.spec.edge_width)
                                    );
                                    let _ = writeln!(
                                        out,
                                        "        commands.entity(id).insert(SpriteMaterial(handle));"
                                    );
                                    let _ = writeln!(out, "    }}");
                                }
                            }
                        }
                    }

                    // TASK-62: animation clip binding (same keys and
                    // defaults as the preview's parse).
                    match parse_clip_binding(&component.values) {
                        ClipBinding::None => {}
                        ClipBinding::EmptyName => {
                            warn(
                                warnings,
                                Some(stable_id),
                                Some("editor.Sprite2D"),
                                format!(
                                    "Sprite2D clip name on entity {} is empty; no animation \
                                     binding emitted",
                                    stable_id
                                ),
                            );
                        }
                        ClipBinding::Malformed => {
                            warn(
                                warnings,
                                Some(stable_id),
                                Some("editor.Sprite2D"),
                                format!(
                                    "Sprite2D clip value on entity {} is not a string; no \
                                     animation binding emitted",
                                    stable_id
                                ),
                            );
                        }
                        ClipBinding::Bound {
                            name,
                            auto_play,
                            auto_play_malformed,
                        } => {
                            if auto_play_malformed {
                                warn(
                                    warnings,
                                    Some(stable_id),
                                    Some("editor.Sprite2D"),
                                    format!(
                                        "Sprite2D clip_auto_play on entity {} is not a bool; \
                                         defaulting to true",
                                        stable_id
                                    ),
                                );
                            }
                            match clips.iter().find(|c| c.name == name) {
                                Some(clip) => {
                                    let atlas = if clip.atlas.is_empty() {
                                        asset
                                    } else {
                                        clip.atlas.as_str()
                                    };
                                    let _ = writeln!(
                                        out,
                                        "    commands.entity(id).insert(SpriteAnimation {{ clip: \"{}\", atlas_image: {}, has_atlas: {} }});",
                                        escape_rust_str(&name),
                                        if atlas.is_empty() {
                                            "Handle::default()".to_string()
                                        } else {
                                            format!(
                                                "asset_server.load(\"{}\")",
                                                escape_rust_str(atlas)
                                            )
                                        },
                                        !atlas.is_empty()
                                    );
                                    let _ = writeln!(
                                        out,
                                        "    commands.entity(id).insert(AnimationPlayback {{ elapsed_ms: 0.0, playing: {}, finished: false, frame_index: None, marker_fires: 0, last_marker: None }});",
                                        auto_play
                                    );
                                }
                                None => {
                                    warn(
                                        warnings,
                                        Some(stable_id),
                                        Some("editor.Sprite2D"),
                                        format!(
                                            "Sprite2D clip '{}' on entity {} is not defined in the \
                                             scene; showing authored sprite (no animation binding \
                                             emitted)",
                                            name, stable_id
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
                "editor.Visible" | "editor.Locked" => {
                    // Editorial-only: silently skipped (documented
                    // mapping, same as dynamic_scene.rs).
                }
                "editor.LogicBinding" => {
                    // TASK-62: gameplay logic is outside the supported
                    // subset. The exported consumer never executes
                    // LogicGraphs; diagnose instead of implying support.
                    let graph = component
                        .values
                        .get("asset_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    warn(
                        warnings,
                        Some(stable_id),
                        Some("editor.LogicBinding"),
                        format!(
                            "LogicBinding on entity {} (graph '{}') is not emitted: the \
                             exported consumer does not execute logic graphs; gameplay \
                             logic is outside the supported subset",
                            stable_id, graph
                        ),
                    );
                }
                other => {
                    if other.starts_with("game.") {
                        // User-defined component
                        let struct_name = struct_name_for_type_id(other);
                        match schemas.iter().find(|s| s.type_id == other) {
                            Some(schema) if schema.exports_to_bevy => {
                                let mut field_inits = Vec::new();
                                for field in &schema.fields {
                                    if matches!(
                                        field.field_type,
                                        FieldType::ComponentRef(_) | FieldType::Enum { .. }
                                    ) {
                                        warn(
                                            warnings,
                                            Some(stable_id),
                                            Some(other),
                                            format!(
                                                "Field '{}' of '{}' on entity {} is a \
                                                 ComponentRef/Enum and is emitted lossily as String",
                                                field.name, other, stable_id
                                            ),
                                        );
                                    }
                                    let rust_ty = rust_type_for_field(&field.field_type);
                                    let val = &component.values;
                                    let field_json = val.get(&field.name);
                                    if let Some(serde_json::Value::Object(_)) = field_json {
                                        if rust_ty != "Vec2" && rust_ty != "Color" {
                                            warn(
                                                warnings,
                                                Some(stable_id),
                                                Some(other),
                                                format!(
                                                    "Field '{}' of '{}' on entity {} has a nested \
                                                     object value that cannot be represented; \
                                                     default emitted",
                                                    field.name, other, stable_id
                                                ),
                                            );
                                        }
                                    }
                                    let init = rust_literal_for_field(rust_ty, field_json);
                                    field_inits.push(format!("{}: {}", field.name, init));
                                }
                                let _ = writeln!(
                                    out,
                                    "    commands.entity(id).insert({} {{ {} }});",
                                    struct_name,
                                    field_inits.join(", ")
                                );
                            }
                            Some(_) => {
                                warn(
                                    warnings,
                                    Some(stable_id),
                                    Some(other),
                                    format!(
                                        "Component '{}' on entity {} has exports_to_bevy=false; skipped",
                                        other, stable_id
                                    ),
                                );
                            }
                            None => {
                                warn(
                                    warnings,
                                    Some(stable_id),
                                    Some(other),
                                    format!(
                                        "Component '{}' on entity {} has no schema; skipped",
                                        other, stable_id
                                    ),
                                );
                            }
                        }
                    } else {
                        warn(
                            warnings,
                            Some(stable_id),
                            Some(other),
                            format!(
                                "Skipping unsupported component '{}' on entity {}",
                                other, stable_id
                            ),
                        );
                    }
                }
            }
        }
        let _ = writeln!(out);
    }

    // Parent-child wiring. Orphan parents are diagnosed and skipped
    // instead of emitting an `ids[...]` lookup that would panic.
    let valid_ids: HashSet<&str> = scene.entities.iter().map(|e| e.id.as_str()).collect();
    let has_children = scene.entities.iter().any(|e| {
        e.parent
            .as_ref()
            .is_some_and(|p| valid_ids.contains(p.as_str()))
    });
    if has_children {
        let _ = writeln!(out, "    // Parent-child hierarchy");
    }
    for entity in &scene.entities {
        if let Some(ref parent_id) = entity.parent {
            if valid_ids.contains(parent_id.as_str()) {
                writeln!(
                    out,
                    "    commands.entity(ids[\"{}\"]).add_child(ids[\"{}\"]);",
                    escape_rust_str(parent_id.as_str()),
                    escape_rust_str(entity.id.as_str())
                );
            } else {
                warn(
                    warnings,
                    Some(entity.id.as_str()),
                    None,
                    format!(
                        "Entity {} parent {} not found in scene; exporting as root",
                        entity.id, parent_id
                    ),
                );
            }
        }
    }

    let _ = writeln!(out, "}}");
}

/// Returns a Rust literal string for a field value.
fn rust_literal_for_field(rust_ty: &str, value: Option<&serde_json::Value>) -> String {
    match value {
        None => default_for_type(rust_ty),
        Some(serde_json::Value::String(s)) => format!("\"{}\".to_string()", escape_rust_str(s)),
        Some(serde_json::Value::Number(n)) => {
            if let Some(f) = n.as_f64() {
                fmt_f32(f as f32)
            } else {
                default_for_type(rust_ty)
            }
        }
        Some(serde_json::Value::Bool(b)) => b.to_string(),
        Some(serde_json::Value::Object(obj)) => {
            if rust_ty == "Vec2" {
                let x = obj.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let y = obj.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                format!("Vec2::new({}, {})", fmt_f32(x), fmt_f32(y))
            } else if rust_ty == "Color" {
                let r = obj.get("r").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let g = obj.get("g").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let b = obj.get("b").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let a = obj.get("a").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                format!(
                    "Color::srgba({}, {}, {}, {})",
                    fmt_f32(r),
                    fmt_f32(g),
                    fmt_f32(b),
                    fmt_f32(a)
                )
            } else {
                default_for_type(rust_ty)
            }
        }
        _ => default_for_type(rust_ty),
    }
}

fn default_for_type(rust_ty: &str) -> String {
    match rust_ty {
        "String" => "String::new()".to_string(),
        "f32" => "0.0".to_string(),
        "bool" => "false".to_string(),
        "Vec2" => "Vec2::ZERO".to_string(),
        "Color" => "Color::WHITE".to_string(),
        "Anchor" => "\"Center\".to_string()".to_string(),
        _ => "Default::default()".to_string(),
    }
}

/// Generates a complete Rust source file from a `SceneDocument`.
pub fn export_rust_source(scene: &SceneDocument, schemas: &[ComponentSchema]) -> CodeGenResult {
    let mut out = String::new();
    let mut warnings = Vec::new();

    // Document-level shapes with no scene.rs representation in the
    // supported subset: diagnose them instead of dropping silently.
    if !scene.instances.is_empty() {
        warn(
            &mut warnings,
            None,
            None,
            format!(
                "{} scene instance(s) are not emitted to scene.rs; \
                 scene instances are outside the supported subset",
                scene.instances.len()
            ),
        );
    }

    // TASK-62: animation clips ride in extension_data. Parse them
    // strictly here (the model's loader is lenient by design): a
    // malformed value, an invalid clip, or a duplicate name is
    // diagnosed and skipped/clamped instead of vanishing. Every
    // other extension_data key stays unemitted and diagnosed.
    let mut raw_clips: Vec<AnimationClip> = Vec::new();
    let mut other_extension_keys: Vec<&str> = Vec::new();
    for (key, value) in &scene.extension_data {
        if key == ANIMATION_CLIPS_KEY {
            match serde_json::from_value::<Vec<AnimationClip>>(value.clone()) {
                Ok(clips) => raw_clips = clips,
                Err(error) => warn(
                    &mut warnings,
                    None,
                    None,
                    format!("Document animation_clips are malformed ({error}); no clips emitted"),
                ),
            }
        } else {
            other_extension_keys.push(key.as_str());
        }
    }
    if !other_extension_keys.is_empty() {
        warn(
            &mut warnings,
            None,
            None,
            format!(
                "Document extension_data keys {:?} are not emitted to scene.rs; \
                 only 'animation_clips' is exported",
                other_extension_keys
            ),
        );
    }
    let mut clips: Vec<AnimationClip> = Vec::new();
    let mut seen_clip_names: HashSet<String> = HashSet::new();
    for clip in raw_clips {
        match clip.validate() {
            Err(error) => warn(
                &mut warnings,
                None,
                None,
                format!(
                    "Animation clip '{}' is invalid and was not emitted: {}",
                    clip.name, error
                ),
            ),
            Ok(()) => {
                if seen_clip_names.insert(clip.name.clone()) {
                    clips.push(clip);
                } else {
                    warn(
                        &mut warnings,
                        None,
                        None,
                        format!(
                            "Duplicate animation clip '{}': the first definition wins and \
                             this one was not emitted",
                            clip.name
                        ),
                    );
                }
            }
        }
    }

    let plan = compute_plan(scene, &clips);

    let needs_anchor = scene
        .entities
        .iter()
        .any(|e| e.components.iter().any(|c| c.type_id == "editor.Sprite2D"));

    emit_header(&mut out, needs_anchor, plan.needs_materials());
    emit_user_structs(&mut out, scene, schemas);
    if !clips.is_empty() {
        emit_clip_types(&mut out, &clips);
    }
    if plan.needs_animation {
        emit_animation_system(&mut out, plan.needs_events);
    }
    if plan.needs_materials() {
        emit_materials(&mut out, &plan);
    }
    emit_plugin_shell(&mut out, &plan);
    emit_spawn_scene(&mut out, scene, schemas, &clips, &plan, &mut warnings);

    if !out.ends_with('\n') {
        out.push('\n');
    }

    CodeGenResult {
        source: out,
        warnings,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Entity, LocalId, StableId};
    use crate::schema::{ComponentSchema, FieldDef};

    /// H2.2: `editor-application::UserSchemaRegistry::with_builtins` moved out
    /// of `editor-bevy` (H1.4 dependency direction). Tests here get a snapshot
    /// of the 6 built-in schemas as `Vec<ComponentSchema>`. The seeds must
    /// mirror the canonical ones in `editor_application::registry::user_schemas`.
    fn builtin_schema_seeds() -> Vec<ComponentSchema> {
        vec![
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                display_name: "Name".to_string(),
                fields: vec![FieldDef {
                    extra: Default::default(),
                    name: "name".to_string(),
                    field_type: FieldType::String,
                    default: serde_json::json!(""),
                    constraints: vec![],
                }],
                exports_to_bevy: true,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                display_name: "Transform 2D".to_string(),
                fields: vec![
                    FieldDef {
                        extra: Default::default(),
                        name: "translation".to_string(),
                        field_type: FieldType::Vec2,
                        default: serde_json::json!({"x": 0.0, "y": 0.0}),
                        constraints: vec![],
                    },
                    FieldDef {
                        extra: Default::default(),
                        name: "rotation".to_string(),
                        field_type: FieldType::F32,
                        default: serde_json::json!(0.0),
                        constraints: vec![],
                    },
                    FieldDef {
                        extra: Default::default(),
                        name: "scale".to_string(),
                        field_type: FieldType::Vec2,
                        default: serde_json::json!({"x": 1.0, "y": 1.0}),
                        constraints: vec![],
                    },
                ],
                exports_to_bevy: true,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                display_name: "Sprite 2D".to_string(),
                fields: vec![
                    FieldDef {
                        extra: Default::default(),
                        name: "asset".to_string(),
                        field_type: FieldType::AssetReference,
                        default: serde_json::json!(""),
                        constraints: vec![],
                    },
                    FieldDef {
                        extra: Default::default(),
                        name: "color".to_string(),
                        field_type: FieldType::Color,
                        default: serde_json::json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}),
                        constraints: vec![],
                    },
                    FieldDef {
                        extra: Default::default(),
                        name: "anchor".to_string(),
                        field_type: FieldType::Anchor,
                        default: serde_json::json!("Center"),
                        constraints: vec![],
                    },
                ],
                exports_to_bevy: true,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Visible"),
                display_name: "Visible".to_string(),
                fields: vec![FieldDef {
                    extra: Default::default(),
                    name: "visible".to_string(),
                    field_type: FieldType::Bool,
                    default: serde_json::json!(true),
                    constraints: vec![],
                }],
                exports_to_bevy: false,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Locked"),
                display_name: "Locked".to_string(),
                fields: vec![FieldDef {
                    extra: Default::default(),
                    name: "locked".to_string(),
                    field_type: FieldType::Bool,
                    default: serde_json::json!(false),
                    constraints: vec![],
                }],
                exports_to_bevy: false,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
                display_name: "Logic Binding".to_string(),
                fields: vec![
                    FieldDef {
                        extra: Default::default(),
                        name: "asset_id".to_string(),
                        field_type: FieldType::AssetReference,
                        default: serde_json::json!(""),
                        constraints: vec![],
                    },
                    FieldDef {
                        extra: Default::default(),
                        name: "version".to_string(),
                        field_type: FieldType::F32,
                        default: serde_json::json!(1.0),
                        constraints: vec![],
                    },
                ],
                exports_to_bevy: true,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
        ]
    }
    use serde_json::json;
    use std::collections::BTreeMap;

    fn make_doc(entities: Vec<Entity>) -> SceneDocument {
        SceneDocument {
            version: "0.1".to_string(),
            scene_id: "scene_001".to_string(),
            name: "Test".to_string(),
            entities,
            instances: BTreeMap::new(),
            extension_data: Default::default(),
        }
    }

    fn name_component(name: &str) -> ComponentInstance {
        ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Name"),
            values: json!({ "name": name }),
        }
    }

    fn transform_component(tx: f32, ty: f32, rot: f32, sx: f32, sy: f32) -> ComponentInstance {
        ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({
                "translation": { "x": tx, "y": ty },
                "rotation": rot,
                "scale": { "x": sx, "y": sy },
            }),
        }
    }

    fn sprite_component(
        asset: &str,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        anchor: &str,
    ) -> ComponentInstance {
        ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: json!({
                "asset": asset,
                "color": { "r": r, "g": g, "b": b, "a": a },
                "anchor": anchor,
            }),
        }
    }

    fn entity(id: &str, name: &str, components: Vec<ComponentInstance>) -> Entity {
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: name.to_string(),
            parent: None,
            components,
            extension_data: Default::default(),
        }
    }

    fn child(id: &str, name: &str, parent_id: &str, components: Vec<ComponentInstance>) -> Entity {
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: name.to_string(),
            parent: Some(StableId::new(parent_id)),
            components,
            extension_data: Default::default(),
        }
    }

    // §Scenario 1: Empty scene — header + plugin only
    #[test]
    fn test_codegen_empty_scene() {
        let doc = make_doc(vec![]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("use bevy::prelude::*;"));
        assert!(result.source.contains("pub struct ScenePlugin"));
        assert!(result.source.contains("fn build(&self, app: &mut App)"));
        assert!(result.source.contains("spawn_scene"));
        assert!(result.warnings.is_empty());
    }

    // §Scenario 2: Header content
    #[test]
    fn test_codegen_header() {
        let doc = make_doc(vec![]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("AUTO-GENERATED"));
        assert!(result.source.contains("Bevy 0.20.1"));
        assert!(result.source.contains("use bevy::prelude::*;"));
    }

    // §Scenario 3: Name component
    #[test]
    fn test_codegen_name_component() {
        let doc = make_doc(vec![entity("e1", "Player", vec![name_component("Player")])]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("Name::new(\"Player\")"));
        assert!(result.source.contains("ids.insert(\"e1\".to_string(), id)"));
    }

    // §Scenario 4: Transform2D fields
    #[test]
    fn test_codegen_transform2d() {
        let doc = make_doc(vec![entity(
            "e1",
            "T",
            vec![transform_component(100.0, 200.0, 0.5, 2.0, 3.0)],
        )]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("Transform::from_translation"));
        assert!(result.source.contains("from_rotation_z(0.5)"));
        assert!(result.source.contains("Vec3::new(100.0, 200.0, 0.0)"));
        assert!(result.source.contains("Vec3::new(2.0, 3.0, 1.0)"));
    }

    // §Scenario 5: Sprite2D fields
    #[test]
    fn test_codegen_sprite2d() {
        let doc = make_doc(vec![entity(
            "e1",
            "S",
            vec![sprite_component(
                "assets/player.png",
                1.0,
                0.0,
                0.0,
                1.0,
                "Center",
            )],
        )]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("Sprite {"));
        assert!(
            result
                .source
                .contains("image: asset_server.load(\"assets/player.png\")")
        );
        assert!(result.source.contains("Color::srgba(1.0, 0.0, 0.0, 1.0)"));
        assert!(
            result
                .source
                .contains("custom_size: Some(Vec2::splat(100.0))")
        );
        assert!(result.source.contains("use bevy::sprite::Anchor;"));
        assert!(result.source.contains("Anchor(Vec2::new(0.0, 0.0))"));
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    }

    // §Scenario 6: All 9 anchor strings map to real Anchor(Vec2) values
    #[test]
    fn test_codegen_all_anchors() {
        let anchors = [
            ("Center", "0.0, 0.0"),
            ("TopLeft", "-0.5, 0.5"),
            ("TopRight", "0.5, 0.5"),
            ("BottomLeft", "-0.5, -0.5"),
            ("BottomRight", "0.5, -0.5"),
            ("TopCenter", "0.0, 0.5"),
            ("BottomCenter", "0.0, -0.5"),
            ("CenterLeft", "-0.5, 0.0"),
            ("CenterRight", "0.5, 0.0"),
        ];
        for (anchor, offset) in anchors {
            let doc = make_doc(vec![entity(
                "e1",
                "S",
                vec![sprite_component("a.png", 1.0, 1.0, 1.0, 1.0, anchor)],
            )]);
            let schemas = builtin_schema_seeds();
            let result = export_rust_source(&doc, &schemas);
            assert!(
                result
                    .source
                    .contains(&format!("Anchor(Vec2::new({}))", offset)),
                "anchor {} should emit Anchor(Vec2::new({}))",
                anchor,
                offset
            );
            assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        }
    }

    // TASK-61: out-of-subset shapes are diagnosed in `warnings`.
    #[test]
    fn test_codegen_unsupported_component_warns() {
        let doc = make_doc(vec![entity(
            "e1",
            "S",
            vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("mystery.Bar"),
                values: json!({ "baz": 1 }),
            }],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1);
        assert_eq!(
            result.warnings[0].component_type_id.as_deref(),
            Some("mystery.Bar")
        );
        assert!(result.warnings[0].message.contains("mystery.Bar"));
    }

    #[test]
    fn test_codegen_empty_asset_and_unknown_anchor_warn() {
        let doc = make_doc(vec![entity(
            "e1",
            "S",
            vec![sprite_component("", 1.0, 1.0, 1.0, 1.0, "Diagonal")],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(!result.source.contains("asset_server.load"));
        assert!(result.source.contains("Anchor(Vec2::new(0.0, 0.0))"));
        assert_eq!(result.warnings.len(), 2, "{:?}", result.warnings);
    }

    #[test]
    fn test_codegen_game_component_without_schema_warns() {
        let doc = make_doc(vec![entity(
            "e1",
            "S",
            vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("game.unknown_thing"),
                values: json!({ "x": 1.0 }),
            }],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1);
        assert!(result.warnings[0].message.contains("has no schema"));
    }

    #[test]
    fn test_codegen_orphan_parent_warns_and_skips() {
        let doc = make_doc(vec![child(
            "c",
            "Child",
            "missing",
            vec![name_component("Child")],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(!result.source.contains("add_child"));
        assert_eq!(result.warnings.len(), 1);
        assert!(result.warnings[0].message.contains("not found"));
    }

    // §Scenario 7: Visible / Locked skipped
    #[test]
    fn test_codegen_editorial_components_skipped() {
        let doc = make_doc(vec![entity(
            "e1",
            "E",
            vec![
                name_component("E"),
                ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("editor.Visible"),
                    values: json!({ "visible": true }),
                },
                ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("editor.Locked"),
                    values: json!({ "locked": false }),
                },
            ],
        )]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        // No mention of Visible or Locked
        assert!(!result.source.contains("Visible"));
        assert!(!result.source.contains("Locked"));
    }

    // §Scenario 8: Parent-child hierarchy
    #[test]
    fn test_codegen_parent_child() {
        let doc = make_doc(vec![
            entity("p", "Parent", vec![name_component("Parent")]),
            child("c", "Child", "p", vec![name_component("Child")]),
        ]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("add_child"));
        assert!(result.source.contains("ids[\"p\"]"));
        assert!(result.source.contains("ids[\"c\"]"));
    }

    // §Scenario 9: User-defined game.* schema struct
    #[test]
    fn test_codegen_user_struct() {
        let mut schemas = builtin_schema_seeds();
        schemas.push(ComponentSchema {
            extra: Default::default(),
            // Use snake_case type_id (the correct convention)
            type_id: crate::schema::ComponentTypeId::new("game.player_health"),
            display_name: "PlayerHealth".to_string(),
            fields: vec![
                FieldDef {
                    extra: Default::default(),
                    name: "hp".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(100.0),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "max_hp".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(100.0),
                    constraints: vec![],
                },
            ],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        });

        let doc = make_doc(vec![entity(
            "e1",
            "Player",
            vec![
                name_component("Player"),
                ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("game.player_health"),
                    values: json!({ "hp": 150.0, "max_hp": 200.0 }),
                },
            ],
        )]);

        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("pub struct PlayerHealth"));
        assert!(result.source.contains("#[derive(Component)]"));
        assert!(result.source.contains("pub hp: f32"));
        assert!(result.source.contains("pub max_hp: f32"));
        // Struct instantiation
        assert!(
            result
                .source
                .contains("PlayerHealth { hp: 150.0, max_hp: 200.0 }")
        );
    }

    // §Scenario 10: struct_name_for_type_id sanitization
    #[test]
    fn test_struct_name_for_type_id() {
        // snake_case → PascalCase
        assert_eq!(
            struct_name_for_type_id("game.player_health"),
            "PlayerHealth"
        );
        // Already PascalCase input: the function uppercases first letter and lowercases
        // the rest — this is the same behavior as the original buggy implementation.
        // Game type IDs should not use PascalCase anyway; use snake_case.
        assert_eq!(struct_name_for_type_id("game.PlayerHealth"), "Playerhealth");
        // SCREAMING_SNAKE → PascalCase (each segment's first letter upper, rest lower)
        assert_eq!(
            struct_name_for_type_id("game.PLAYER_HEALTH"),
            "PlayerHealth"
        );
        assert_eq!(struct_name_for_type_id("game.2d"), "_2d");
        assert_eq!(struct_name_for_type_id("game.abc_def"), "AbcDef");
    }

    // §Scenario 11: rust_type_for_field
    #[test]
    fn test_rust_type_for_field() {
        assert_eq!(rust_type_for_field(&FieldType::String), "String");
        assert_eq!(rust_type_for_field(&FieldType::F32), "f32");
        assert_eq!(rust_type_for_field(&FieldType::Bool), "bool");
        assert_eq!(rust_type_for_field(&FieldType::Vec2), "Vec2");
        assert_eq!(rust_type_for_field(&FieldType::Color), "Color");
        assert_eq!(rust_type_for_field(&FieldType::Anchor), "String");
        assert_eq!(rust_type_for_field(&FieldType::AssetReference), "String");
    }

    // §Scenario 12: snapshot — full output structure
    #[test]
    fn test_codegen_snapshot_full_output() {
        let mut schemas = builtin_schema_seeds();
        schemas.push(ComponentSchema {
            extra: Default::default(),
            // Use snake_case type_id (the correct convention)
            type_id: crate::schema::ComponentTypeId::new("game.player_health"),
            display_name: "PlayerHealth".to_string(),
            fields: vec![FieldDef {
                extra: Default::default(),
                name: "hp".to_string(),
                field_type: FieldType::F32,
                default: serde_json::json!(100.0),
                constraints: vec![],
            }],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        });

        let doc = make_doc(vec![entity(
            "e1",
            "Player",
            vec![
                name_component("Player"),
                transform_component(100.0, 200.0, 0.0, 1.0, 1.0),
                sprite_component("assets/player.png", 1.0, 0.0, 0.0, 1.0, "Center"),
                ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("game.player_health"),
                    values: json!({ "hp": 150.0 }),
                },
            ],
        )]);

        let result = export_rust_source(&doc, &schemas);
        let src = &result.source;

        // Header
        assert!(src.contains("AUTO-GENERATED"));
        assert!(src.contains("use bevy::prelude::*;"));

        // User struct
        assert!(src.contains("pub struct PlayerHealth"));
        assert!(src.contains("#[derive(Component)]"));

        // Plugin shell
        assert!(src.contains("pub struct ScenePlugin"));
        assert!(src.contains("impl Plugin for ScenePlugin"));
        assert!(src.contains("app.add_systems(Startup, spawn_scene)"));

        // Spawn function
        assert!(src.contains(
            "pub fn spawn_scene(mut commands: Commands, asset_server: Res<AssetServer>)"
        ));
        assert!(src.contains("HashMap<String, Entity>"));
        assert!(src.contains("ids.insert(\"e1\".to_string(), id)"));
        assert!(src.contains("Name::new(\"Player\")"));
        assert!(src.contains("Transform::from_translation"));
        assert!(src.contains("Sprite {"));
        assert!(src.contains("PlayerHealth { hp: 150.0 }"));
    }

    // ── TASK-62: presets, clips, marker events ─────────────────────────

    fn walk_clip() -> editor_model::animation_clip::AnimationClip {
        let mut clip = editor_model::animation_clip::AnimationClip::regular_grid(
            "walk",
            "atlas.png",
            32,
            32,
            2,
            0,
            4,
            200,
            true,
        );
        clip.markers = vec![
            editor_model::animation_clip::AnimationMarker {
                name: "beat".to_string(),
                elapsed_ms: 200,
            },
            editor_model::animation_clip::AnimationMarker {
                name: "step".to_string(),
                elapsed_ms: 600,
            },
        ];
        clip
    }

    fn sprite_with_extra(extra: serde_json::Value) -> ComponentInstance {
        let mut values = json!({
            "asset": "atlas.png",
            "color": { "r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0 },
            "anchor": "Center",
        });
        values
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            values,
        }
    }

    #[test]
    fn test_codegen_flash_preset_emitted_with_params_and_shader() {
        let sprite =
            sprite_with_extra(json!({"material_preset": "Flash", "material_intensity": 0.5}));
        let doc = make_doc(vec![entity("e1", "Hero", vec![sprite])]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        assert!(result.source.contains("pub struct SpriteFlashMaterial"));
        assert!(result.source.contains("Vec4::new(0.5, 0.0, 0.0, 0.0)"));
        assert!(result.source.contains("SpriteMaterial(handle)"));
        // Same shader source as the preview (verbatim include).
        assert!(result.source.contains("flash_params"));
        assert!(result.source.contains("pub fn flash_mix_color"));
        assert!(
            result
                .source
                .contains("app.add_plugins(PresetMaterialsPlugin);")
        );
    }

    #[test]
    fn test_codegen_dissolve_preset_emitted_with_params() {
        let sprite = sprite_with_extra(json!({
            "material_preset": "Dissolve",
            "material_threshold": 0.7,
            "material_edge_width": 0.1
        }));
        let doc = make_doc(vec![entity("e1", "Ghost", vec![sprite])]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        assert!(result.source.contains("pub struct SpriteDissolveMaterial"));
        assert!(result.source.contains("Vec4::new(0.7, 0.1, 8.0, 0.0)"));
        assert!(result.source.contains("dissolve_value_noise"));
        assert!(result.source.contains("DissolveFragment"));
    }

    #[test]
    fn test_codegen_unsupported_preset_warns_and_emits_no_material() {
        let sprite = sprite_with_extra(json!({"material_preset": "Sparkle"}));
        let doc = make_doc(vec![entity("e1", "Hero", vec![sprite])]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert!(result.warnings[0].message.contains("Sparkle"));
        assert!(result.warnings[0].message.contains("unsupported"));
        assert!(!result.source.contains("SpriteFlashMaterial"));
        assert!(!result.source.contains("SpriteMaterial(handle)"));
    }

    #[test]
    fn test_codegen_preset_without_image_warns() {
        let mut sprite =
            sprite_with_extra(json!({"material_preset": "Flash", "material_intensity": 0.5}));
        sprite.values["asset"] = json!("");
        let doc = make_doc(vec![entity("e1", "Hero", vec![sprite])]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("requires a sprite image")),
            "{:?}",
            result.warnings
        );
        assert!(!result.source.contains("SpriteMaterial(handle)"));
    }

    #[test]
    fn test_codegen_clip_emitted_with_binding_and_marker_events() {
        let mut doc = make_doc(vec![entity(
            "e1",
            "Hero",
            vec![sprite_with_extra(
                json!({"clip": "walk", "clip_auto_play": true}),
            )],
        )]);
        doc.upsert_animation_clip(walk_clip());
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        let src = &result.source;
        assert!(src.contains("pub static CLIPS"));
        assert!(src.contains("name: \"walk\""));
        assert!(src.contains("atlas: \"atlas.png\""));
        assert!(src.contains("frame_duration_ms: 200"));
        assert!(src.contains("looping: true"));
        assert!(src.contains("ClipMarker { name: \"beat\", elapsed_ms: 200 }"));
        assert!(src.contains("ClipMarker { name: \"step\", elapsed_ms: 600 }"));
        assert!(src.contains("ClipFrame { x: 32, y: 0, w: 32, h: 32 }"));
        assert!(src.contains("SpriteAnimation { clip: \"walk\""));
        assert!(src.contains("playing: true"));
        assert!(src.contains("pub struct AnimationMarkerFired"));
        assert!(src.contains("app.add_message::<AnimationMarkerFired>();"));
        assert!(src.contains("app.add_systems(Update, advance_animations);"));
    }

    // TASK-822/E3-01 (AC5): authored per-frame exposures export
    // as-is (never averaged); uniform clips export the empty list.
    #[test]
    fn test_codegen_variable_durations_export_without_averaging() {
        let mut doc = make_doc(vec![entity(
            "e1",
            "Hero",
            vec![sprite_with_extra(
                json!({"clip": "walk", "clip_auto_play": true}),
            )],
        )]);
        let mut clip = walk_clip();
        clip.set_frame_duration_ticks(0, 9)
            .expect("9 ticks accepted");
        doc.upsert_animation_clip(clip);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        let src = &result.source;
        assert!(
            src.contains("frame_durations_ms: &[150, 200, 200, 200]"),
            "variable exposures exported verbatim"
        );
        assert!(src.contains("pub fn frame_duration_at"));
        // Uniform legacy clip still exports the empty fallback.
        let mut doc2 = make_doc(vec![entity(
            "e1",
            "Hero",
            vec![sprite_with_extra(json!({"clip": "walk"}))],
        )]);
        doc2.upsert_animation_clip(walk_clip());
        let result2 = export_rust_source(&doc2, &builtin_schema_seeds());
        assert!(result2.source.contains("frame_durations_ms: &[]"));
    }

    #[test]
    fn test_codegen_clip_auto_play_false_emitted_not_playing() {
        let mut doc = make_doc(vec![entity(
            "e1",
            "Hero",
            vec![sprite_with_extra(
                json!({"clip": "walk", "clip_auto_play": false}),
            )],
        )]);
        doc.upsert_animation_clip(walk_clip());
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        assert!(result.source.contains("playing: false"));
    }

    #[test]
    fn test_codegen_undefined_clip_binding_warns() {
        let doc = make_doc(vec![entity(
            "e1",
            "Hero",
            vec![sprite_with_extra(json!({"clip": "missing"}))],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert!(result.warnings[0].message.contains("'missing'"));
        assert!(result.warnings[0].message.contains("not defined"));
        assert!(!result.source.contains("SpriteAnimation"));
    }

    #[test]
    fn test_codegen_invalid_clip_warns_and_is_not_emitted() {
        let mut doc = make_doc(vec![entity(
            "e1",
            "Hero",
            vec![sprite_with_extra(json!({"clip": "broken"}))],
        )]);
        let mut broken = walk_clip();
        broken.name = "broken".to_string();
        broken.frames.clear();
        doc.upsert_animation_clip(broken);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("Animation clip 'broken' is invalid")),
            "{:?}",
            result.warnings
        );
        assert!(!result.source.contains("name: \"broken\""));
    }

    #[test]
    fn test_codegen_malformed_and_duplicate_clips_warn() {
        let mut doc = make_doc(vec![]);
        doc.extension_data
            .insert("animation_clips".to_string(), json!("not-a-clip-list"));
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert!(result.warnings[0].message.contains("malformed"));

        let mut doc = make_doc(vec![]);
        doc.extension_data.insert(
            "animation_clips".to_string(),
            serde_json::to_value(vec![walk_clip(), walk_clip()]).unwrap(),
        );
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert!(
            result.warnings[0]
                .message
                .contains("Duplicate animation clip 'walk'")
        );
    }

    #[test]
    fn test_codegen_other_extension_keys_warn_but_clips_export_silently() {
        let mut doc = make_doc(vec![]);
        doc.upsert_animation_clip(walk_clip());
        doc.extension_data
            .insert("gameplay_state".to_string(), json!({"score": 3}));
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert!(result.warnings[0].message.contains("gameplay_state"));
        assert!(result.source.contains("name: \"walk\""));
    }

    #[test]
    fn test_codegen_logic_binding_warns_not_executed() {
        let doc = make_doc(vec![entity(
            "e1",
            "Hero",
            vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
                values: json!({ "asset_id": "graphs/walk-cycle", "version": 1 }),
            }],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert_eq!(
            result.warnings[0].component_type_id.as_deref(),
            Some("editor.LogicBinding")
        );
        assert!(
            result.warnings[0]
                .message
                .contains("does not execute logic graphs")
        );
        assert!(result.warnings[0].message.contains("graphs/walk-cycle"));
    }
}
