//! TASK-584 (PG-14): the exported Player must show and sound
//! the same game — real atlas crops, transparency, font
//! resolution, two moving clip instants, the pickup effect,
//! exactly-one WAV per jump/pickup/victory (playable silent
//! without a device), actionable diagnostics for unsupported
//! rig/shader/plugin, and package reference/licence coverage.
//!
//! Layers (declared honestly):
//! - Pure resolution + Bevy `Sprite`/`AudioPlayer` component
//!   fidelity run by default (no GPU rasterization, no audio
//!   output device).
//! - Audible playback is NOT_RUN headless (TASK-226 pattern).
//! - GPU rasterization is the `#[ignore]`d offscreen test at
//!   the bottom (explicit run, like the harness offscreen
//!   suite); without a wgpu backend it fails with its NOT_RUN
//!   message instead of fabricating pixels.
//!
//! Run: `bld rust cargo test -p editor-bevy --test player_presentation`

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use editor_bevy::player_presentation::{
    AudioCue, AudioCueBus, CueFire, MatchObservation, PresentationDecl, PresentationSupport,
    clip_sample_instants, compare_sprite_material, cues_for_transition, decl_from_values,
    default_cue_bank, diagnose_presentation, pickup_effect_for, resolve_font, resolve_sprite,
    verify_package,
};
use editor_model::animation_clip::{AnimationClip, AtlasRect};
use serde_json::{Value, json};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn campana() -> PathBuf {
    repo_root().join("examples/lumi/campana")
}

/// The lumi sheet is 256×32 (`examples/lumi/arte/lumi.png`):
/// four 64×32 walk frames over it.
fn walk_clip() -> AnimationClip {
    AnimationClip::regular_grid("walk", "lumi.png", 64, 32, 4, 0, 4, 120, true)
}

fn sprite_values(extra: Value) -> Value {
    let mut values = json!({
        "asset": "lumi.png",
        "clip": "walk",
        "color": {"r": 1.0, "g": 0.9, "b": 0.8, "a": 0.5},
        "anchor": "Center"
    });
    values
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    values
}

#[test]
fn atlas_crop_transparency_and_uv_resolved() {
    let clip = walk_clip();
    let resolved = resolve_sprite(&sprite_values(json!({})), &[clip], Some((256, 32)), 0);
    assert_eq!(resolved.asset, "lumi.png", "clip atlas is the blit image");
    assert_eq!(
        resolved.rect,
        Some(AtlasRect {
            x: 0,
            y: 0,
            w: 64,
            h: 32
        }),
        "first frame crop"
    );
    assert_eq!(
        resolved.alpha(),
        0.5,
        "authored transparency survives resolution"
    );
    assert_eq!(resolved.tint, [1.0, 0.9, 0.8, 0.5]);
    assert_eq!(resolved.custom_size, None, "natural frame size, not a quad");
    let uv = resolved.uv.expect("sheet size known -> uv");
    assert!(
        (uv[0] - 0.0).abs() < 1e-6 && (uv[2] - 0.25).abs() < 1e-6,
        "uv x span: {uv:?}"
    );
    assert!(
        (uv[1] - 0.0).abs() < 1e-6 && (uv[3] - 1.0).abs() < 1e-6,
        "uv y span: {uv:?}"
    );
    assert_eq!(resolved.clip.as_deref(), Some("walk"));
}

#[test]
fn two_clip_instants_move() {
    let clip = walk_clip();
    let [t0, t1] = clip_sample_instants(&clip);
    let values = sprite_values(json!({}));
    let at0 = resolve_sprite(&values, &[clip.clone()], Some((256, 32)), t0);
    let at1 = resolve_sprite(&values, &[clip], Some((256, 32)), t1);
    assert_ne!(
        at0.rect, at1.rect,
        "two instants must not be the same static crop"
    );
    assert_eq!(at0.rect.unwrap().x, 0);
    assert_eq!(
        at1.rect.unwrap().x,
        64,
        "second instant shows the second frame"
    );
    // Wrap: one full cycle later the looping clip is frame 0 again.
    let wrapped = resolve_sprite(&values, &[walk_clip()], Some((256, 32)), 480);
    assert_eq!(
        wrapped.rect, at0.rect,
        "looping clip wraps deterministically"
    );
}

// TASK-775 AC2/AC3: the authored preset survives Player resolution
// at two frame instants, with serialized parameters (preset, shader
// resource, uniform lanes) identical to the scene/GUI description.
#[test]
fn material_survives_player_resolution_at_two_instants() {
    let clip = walk_clip();
    let [t0, t1] = clip_sample_instants(&clip);
    for (preset, extra, lanes) in [
        (
            "Flash",
            json!({"material_intensity": 0.3}),
            json!([0.3_f32, 0.0, 0.0, 0.0]),
        ),
        (
            "Dissolve",
            json!({"material_threshold": 0.7, "material_edge_width": 0.1}),
            json!([0.7_f32, 0.1_f32, 8.0, 0.0]),
        ),
    ] {
        let mut authored = json!({"material_preset": preset});
        authored
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let values = sprite_values(authored);
        for at_ms in [t0, t1] {
            let comparison = compare_sprite_material(
                &values,
                std::slice::from_ref(&clip),
                Some((256, 32)),
                at_ms,
            );
            assert_eq!(comparison.time_ms, at_ms);
            assert!(
                comparison.equal,
                "{preset} at {at_ms}ms: scene {:?} != player {:?}",
                comparison.scene, comparison.player
            );
            assert_eq!(comparison.player["preset"], preset);
            assert_eq!(comparison.player["params"], lanes);
            assert_eq!(
                comparison.player["shader"],
                format!("shaders/sprite_{}.wesl", preset.to_ascii_lowercase())
            );
            let resolved =
                resolve_sprite(&values, std::slice::from_ref(&clip), Some((256, 32)), at_ms);
            assert_eq!(
                resolved.material.serialized_params(),
                comparison.scene,
                "{preset} resolved spec is the scene serialized spec"
            );
        }
    }
    // No preset and unsupported spellings resolve to None on both
    // sides (the raw spelling is diagnosed by decl_from_values).
    for values in [
        sprite_values(json!({})),
        sprite_values(json!({"material_preset": "Sparkle"})),
    ] {
        let comparison = compare_sprite_material(&values, &[], None, 0);
        assert!(comparison.equal);
        assert_eq!(comparison.player["preset"], "None");
        assert_eq!(comparison.player["shader"], "");
    }
}

#[test]
fn unbound_and_empty_sprites_resolve_without_substitution() {
    let plain = resolve_sprite(&json!({"asset": "hero.png"}), &[], None, 0);
    assert_eq!(plain.asset, "hero.png");
    assert_eq!(plain.rect, None, "whole image, no crop invented");
    assert_eq!(
        plain.tint,
        [1.0, 1.0, 1.0, 1.0],
        "default white opaque tint"
    );

    let quad = resolve_sprite(&json!({"color": {"r": 0.2, "a": 0.75}}), &[], None, 0);
    assert_eq!(
        quad.asset, "",
        "empty asset stays a color quad (preview parity)"
    );
    assert_eq!(quad.custom_size, Some([100.0, 100.0]));
    assert_eq!(quad.alpha(), 0.75);
}

#[test]
fn resolved_sprite_spawns_exact_bevy_sprite() {
    use bevy::asset::AssetPlugin;
    use bevy::prelude::*;
    use editor_bevy::player_presentation::atlas_rect_to_bevy;

    let resolved = resolve_sprite(
        &sprite_values(json!({})),
        &[walk_clip()],
        Some((256, 32)),
        120,
    );
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(AssetPlugin::default());
    app.add_plugins(ImagePlugin::default());
    let mut image = Image::default();
    image.data = Some(vec![200u8; 256 * 32 * 4]);
    let handle = app.world_mut().resource_mut::<Assets<Image>>().add(image);

    let rect = atlas_rect_to_bevy(resolved.rect.expect("clip crop"));
    let entity = app
        .world_mut()
        .spawn(Sprite {
            image: handle.clone(),
            rect: Some(rect),
            color: Color::srgba(
                resolved.tint[0],
                resolved.tint[1],
                resolved.tint[2],
                resolved.tint[3],
            ),
            custom_size: None,
            ..default()
        })
        .id();
    app.update();
    let sprite = app.world().get::<Sprite>(entity).expect("sprite attached");
    assert_eq!(sprite.image, handle);
    assert_eq!(sprite.rect, Some(rect));
    assert_eq!(
        sprite.rect.unwrap().min,
        Vec2::new(64.0, 0.0),
        "second-frame crop in Bevy space"
    );
    let alpha = sprite.color.alpha();
    assert!(
        (alpha - 0.5).abs() < 1e-6,
        "transparency reaches the Bevy sprite: {alpha}"
    );
}

#[test]
fn font_resolution_present_missing_and_unsupported() {
    let refs: BTreeSet<String> = ["hud.ttf".to_string()].into_iter().collect();

    let ok = resolve_font(&json!({"font": "hud.ttf"}), &refs);
    assert_eq!(ok.font_asset.as_deref(), Some("hud.ttf"));
    assert!(ok.diagnostics.is_empty());

    let undeclared = resolve_font(&json!({}), &refs);
    assert_eq!(undeclared.font_asset, None);
    assert!(
        undeclared.diagnostics.is_empty(),
        "no declaration, no diagnostic"
    );

    let missing = resolve_font(&json!({"font_asset": "other.otf"}), &refs);
    assert_eq!(missing.font_asset, None);
    assert_eq!(missing.diagnostics.len(), 1);
    assert_eq!(missing.diagnostics[0].code, "missing_file");
    assert!(missing.diagnostics[0].blocking);
    assert!(
        missing.diagnostics[0]
            .hint
            .as_deref()
            .unwrap_or("")
            .contains("package")
    );

    let bogus = resolve_font(&json!({"font": "hud.xyz"}), &refs);
    assert_eq!(bogus.diagnostics.len(), 1);
    assert_eq!(bogus.diagnostics[0].code, "unsupported_graphic");
}

#[test]
fn pickup_effect_comes_from_runtime_constants_and_sprite() {
    let resolved = resolve_sprite(
        &sprite_values(json!({})),
        &[walk_clip()],
        Some((256, 32)),
        0,
    );
    let effect = pickup_effect_for(&resolved);
    assert_eq!(
        effect.fragments,
        gameplay_runtime::collision::BURST_FRAGMENTS
    );
    assert_eq!(
        effect.life_secs,
        gameplay_runtime::collision::BURST_LIFE_SECS
    );
    assert_eq!(
        effect.fragment_size_px,
        gameplay_runtime::collision::BURST_FRAGMENT_SIZE
    );
    assert_eq!(effect.source_asset, "lumi.png");
    assert_eq!(
        effect.source_rect, resolved.rect,
        "burst reuses the pickup's own crop"
    );
    assert_eq!(
        effect.tint[3], 1.0,
        "burst starts opaque (fades during its life)"
    );
}

#[test]
fn unsupported_rig_shader_plugin_font_are_actionable_diagnostics() {
    let support = PresentationSupport::default();
    let decls = vec![
        PresentationDecl {
            entity: "Hero".into(),
            component_type: "editor.Rig".into(),
            uses_rig: true,
            ..Default::default()
        },
        decl_from_values(
            "Slime",
            "editor.Sprite2D",
            &json!({"material_preset": "Sparkle"}),
        ),
        PresentationDecl {
            entity: "Portal".into(),
            component_type: "game.Portal".into(),
            plugin_id: Some("game.Portal".into()),
            ..Default::default()
        },
        decl_from_values("Hud", "editor.Text", &json!({"font": "hud.ttf"})),
        decl_from_values(
            "Coin",
            "editor.Sprite2D",
            &json!({"material_preset": "Flash"}),
        ),
    ];
    let diagnostics = diagnose_presentation(&decls, &support);
    let by_code = |code: &str| diagnostics.iter().filter(|d| d.code == code).count();
    assert_eq!(
        by_code("unsupported_graphic"),
        3,
        "rig + shader + font: {diagnostics:?}"
    );
    assert_eq!(by_code("unsupported_plugin"), 1);
    assert!(
        diagnostics
            .iter()
            .all(|d| d.blocking && d.hint.as_deref().is_some_and(|h| !h.is_empty())),
        "every gap is blocking with a remediation hint"
    );
    assert!(
        diagnostics
            .iter()
            .any(|d| d.reference.as_deref() == Some("Sparkle")),
        "the offending preset is named"
    );

    // Explicit support silences exactly what it declares — the
    // Flash decl was already supported by the baseline.
    let mut explicit = PresentationSupport::default();
    explicit.rig_explicitly_supported = true;
    explicit.supported_shader_presets.insert("Sparkle".into());
    explicit.supported_plugins.insert("game.Portal".into());
    explicit.supported_fonts.insert("hud.ttf".into());
    assert!(
        diagnose_presentation(&decls, &explicit).is_empty(),
        "declared support resolves every diagnostic"
    );
}

#[test]
fn cue_bank_bytes_match_committed_campaign_wavs() {
    let bank = default_cue_bank();
    for entry in &bank {
        let slug = entry
            .asset_ref
            .trim_start_matches("audio/")
            .trim_end_matches(".wav");
        let committed = std::fs::read(campana().join(format!("audio/{slug}.wav")))
            .unwrap_or_else(|e| panic!("campaign wav {slug} readable: {e}"));
        assert_eq!(
            entry.wav_bytes, committed,
            "cue {} regenerates the shipped WAV byte for byte",
            entry.asset_ref
        );
        assert!(entry.duration_ms > 0.0 && entry.sample_rate_hz > 0);
    }
}

#[test]
fn cues_fire_exactly_once_per_event() {
    let mut bus = AudioCueBus::new(default_cue_bank(), true);
    assert_eq!(
        bus.fire(AudioCue::Jump, "jump@10", 10),
        CueFire::PlayedAudible
    );
    assert_eq!(
        bus.fire(AudioCue::Pickup, "pickup@20", 20),
        CueFire::PlayedAudible
    );
    assert_eq!(
        bus.fire(AudioCue::Victory, "win@99", 99),
        CueFire::PlayedAudible
    );
    assert_eq!(
        bus.fire(AudioCue::Jump, "jump@10", 10),
        CueFire::DuplicateIgnored
    );
    assert_eq!(bus.played().len(), 3, "duplicate event id records nothing");
    assert!(bus.played().iter().all(|p| p.audible));
    assert_eq!(bus.played()[1].asset_ref, "audio/recogida.wav");
    assert!(bus.warnings().is_empty());
    assert!(bus.is_playable());
}

#[test]
fn silent_mode_stays_playable_with_warning() {
    let mut bus = AudioCueBus::new(default_cue_bank(), false);
    for (cue, id) in [
        (AudioCue::Jump, "j1"),
        (AudioCue::Pickup, "p1"),
        (AudioCue::Victory, "w1"),
    ] {
        assert_eq!(bus.fire(cue, id, 1), CueFire::RecordedSilent);
    }
    assert_eq!(bus.played().len(), 3);
    assert!(
        bus.played().iter().all(|p| !p.audible),
        "recorded, never claimed audible"
    );
    assert!(bus.is_playable(), "no device must not stop the game");
    assert!(!bus.warnings().is_empty(), "the silent mode is announced");
    assert!(
        bus.warnings().iter().any(|w| w.contains("NOT_RUN")),
        "warning declares the audible NOT_RUN layer: {:?}",
        bus.warnings()
    );
}

#[test]
fn transition_derivation_is_pure_and_ordered() {
    let cues = cues_for_transition(MatchObservation {
        jump_rising_edge: true,
        score_before: 1,
        score_after: 3,
        was_win: false,
        is_win: true,
    });
    assert_eq!(
        cues,
        vec![
            AudioCue::Jump,
            AudioCue::Pickup,
            AudioCue::Pickup,
            AudioCue::Victory
        ]
    );
    let quiet = cues_for_transition(MatchObservation {
        jump_rising_edge: false,
        score_before: 3,
        score_after: 3,
        was_win: true,
        is_win: true,
    });
    assert!(quiet.is_empty(), "steady win tick refires nothing");
}

#[test]
fn cue_wav_has_a_real_bevy_audio_consumer() {
    use bevy::asset::AssetPlugin;
    use bevy::audio::{AudioPlayer, AudioPlugin, AudioSource, Decodable, PlaybackSettings, Source};
    use bevy::prelude::*;
    use bevy::transform::TransformPlugin;

    let bank = default_cue_bank();
    let victory = &bank[2];
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.add_plugins(AssetPlugin::default());
    app.add_plugins(AudioPlugin::default());

    let handle = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(AudioSource {
            bytes: victory.wav_bytes.clone().into(),
        });
    let entity = app
        .world_mut()
        .spawn((AudioPlayer::new(handle.clone()), PlaybackSettings::ONCE))
        .id();
    app.update();
    assert!(
        app.world()
            .get::<AudioPlayer<AudioSource>>(entity)
            .is_some()
    );

    let asset = app
        .world()
        .resource::<Assets<AudioSource>>()
        .get(&handle)
        .expect("asset stored");
    assert_eq!(
        &asset.bytes[..],
        &victory.wav_bytes[..],
        "consumer holds the cue WAV verbatim"
    );
    let mut decoder = asset.decoder();
    assert_eq!(decoder.channels().get(), 1, "mono cue");
    assert_eq!(decoder.sample_rate().get(), victory.sample_rate_hz);
    let duration = decoder.total_duration().expect("hound reports duration");
    let expected = std::time::Duration::from_millis(victory.duration_ms.round() as u64);
    assert!(
        duration.abs_diff(expected) <= std::time::Duration::from_millis(1),
        "decoded duration {duration:?} vs bank {expected:?}"
    );
    assert!(
        decoder.next().is_some(),
        "decoder yields samples (not an empty WAV)"
    );
}

fn scratch_package(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("task584-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(dir.join("audio")).unwrap();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    for slug in ["salto", "recogida", "victoria"] {
        std::fs::copy(
            campana().join(format!("audio/{slug}.wav")),
            dir.join(format!("audio/{slug}.wav")),
        )
        .unwrap();
    }
    std::fs::copy(
        repo_root().join("examples/lumi/arte/lumi.png"),
        dir.join("data/lumi.png"),
    )
    .unwrap();
    std::fs::copy(
        campana().join("scenes/nivel-1.scene.json"),
        dir.join("data/nivel-1.scene.json"),
    )
    .unwrap();
    dir
}

fn package_refs() -> Vec<String> {
    [
        "audio/salto.wav",
        "audio/recogida.wav",
        "audio/victoria.wav",
        "data/lumi.png",
        "data/nivel-1.scene.json",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

#[test]
fn package_references_and_licences_inside_transferred_folder() {
    let dir = scratch_package("ok");
    std::fs::write(
        dir.join("LICENSES.txt"),
        "Player template: MIT OR Apache-2.0\nProject files: salto.wav recogida.wav victoria.wav lumi.png nivel-1.scene.json\n",
    )
    .unwrap();
    let report = verify_package(&dir, &package_refs(), "LICENSES.txt");
    assert!(report.is_ok(), "complete package verifies: {report:?}");
    assert_eq!(report.checked, 5);
    assert_eq!(report.license_file.as_deref(), Some("LICENSES.txt"));

    // Missing file: actionable MissingFile diagnostic.
    std::fs::remove_file(dir.join("audio/victoria.wav")).unwrap();
    let report = verify_package(&dir, &package_refs(), "LICENSES.txt");
    assert_eq!(report.missing, vec!["audio/victoria.wav".to_string()]);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "missing_file" && d.blocking)
    );

    // Uncovered basename: named in the licence diagnostic.
    std::fs::copy(
        campana().join("audio/victoria.wav"),
        dir.join("audio/victoria.wav"),
    )
    .unwrap();
    std::fs::write(
        dir.join("LICENSES.txt"),
        "salto.wav recogida.wav victoria.wav nivel-1.scene.json\n",
    )
    .unwrap();
    let report = verify_package(&dir, &package_refs(), "LICENSES.txt");
    assert_eq!(report.unlicensed, vec!["data/lumi.png".to_string()]);
    assert!(
        report.diagnostics.iter().any(|d| {
            d.code == "missing_file" && d.reference.as_deref() == Some("data/lumi.png")
        })
    );

    // Path escape is reported, never followed outside the folder.
    let mut refs = package_refs();
    refs.push("../secret.wav".to_string());
    let report = verify_package(&dir, &refs, "LICENSES.txt");
    assert!(report.missing.contains(&"../secret.wav".to_string()));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn level1_sprites_resolve_to_their_authored_assets() {
    let scene: Value = serde_json::from_str(
        &std::fs::read_to_string(campana().join("scenes/nivel-1.scene.json")).unwrap(),
    )
    .unwrap();
    let clip = walk_clip();
    let mut with_asset = 0usize;
    for entity in scene["entities"].as_array().expect("entities") {
        for component in entity["components"].as_array().expect("components") {
            if component["type_id"] != "editor.Sprite2D" {
                continue;
            }
            let values = &component["values"];
            let resolved = resolve_sprite(values, &[clip.clone()], Some((256, 32)), 0);
            let authored = values["asset"].as_str().unwrap_or("");
            assert_eq!(
                resolved.asset, authored,
                "no substituted drawing for {}",
                entity["name"]
            );
            if !authored.is_empty() {
                with_asset += 1;
                assert!(
                    resolved.custom_size.is_none(),
                    "real asset keeps natural size"
                );
            }
        }
    }
    assert!(
        with_asset >= 2,
        "player and goal carry lumi.png in level 1 (got {with_asset})"
    );
}

fn token_input(token: &str) -> gameplay_runtime::TickInput {
    use gameplay_runtime::TickInput;
    match token {
        "R" => TickInput::RIGHT,
        "RJ" => TickInput {
            left: false,
            right: true,
            jump: true,
        },
        "J" => TickInput::JUMP,
        "L" => TickInput::LEFT,
        "LJ" => TickInput {
            left: true,
            right: false,
            jump: true,
        },
        _ => TickInput::NONE,
    }
}

/// Play level 1 with the committed win script on the real
/// manual-clock gameplay stack. With `present`, every tick also
/// resolves the player sprite, derives cues and fires them on
/// a silent bus — presentation reads only. Returns the
/// per-tick `(x, y, score, outcome)` trajectory and the cue
/// counts (all zero when `present` is false).
fn run_level1(present: bool) -> (Vec<(f32, f32, u32, String)>, [usize; 3]) {
    use bevy::asset::AssetPlugin;
    use bevy::input::InputPlugin;
    use bevy::prelude::*;
    use gameplay_runtime::{
        MatchOutcome, PlayerController, add_gameplay_plugins, apply_tick_input, reset_match_state,
        set_manual_clock,
    };

    let scene: Value = serde_json::from_str(
        &std::fs::read_to_string(campana().join("scenes/nivel-1.scene.json")).unwrap(),
    )
    .unwrap();
    let tokens: Vec<String> = std::fs::read_to_string(campana().join("scripts/nivel-1.win.txt"))
        .unwrap()
        .split_whitespace()
        .map(str::to_string)
        .collect();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.add_plugins(AssetPlugin::default());
    add_gameplay_plugins(&mut app, true);
    let tick_dt = std::time::Duration::from_secs_f32(gameplay_runtime::DEFAULT_TICK_DT_SECS);
    set_manual_clock(app.world_mut(), tick_dt);
    app.update();

    let doc = examples_bevy_harness::scene_asset_from_editor_scene_json(
        &scene,
        "scenes/nivel-1.scene.json",
    );
    examples_bevy_harness::loader::spawn_scene_asset(app.world_mut(), &doc);
    reset_match_state(app.world_mut());

    let player_values = json!({"asset": "lumi.png", "color": {"a": 1.0}});
    let mut bus = AudioCueBus::new(default_cue_bank(), false);
    let mut counts = [0usize; 3];
    let mut trajectory = Vec::new();
    let mut prev_jump = false;
    let mut prev_score = 0u32;
    let mut prev_outcome = MatchOutcome::Playing;

    for (tick, token) in tokens.iter().enumerate() {
        let input = token_input(token);
        let rising = input.jump && !prev_jump;
        prev_jump = input.jump;
        apply_tick_input(app.world_mut(), &input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();

        let state = app
            .world()
            .resource::<gameplay_runtime::MatchState>()
            .clone();
        let world = app.world();
        let mut position = None;
        for entity in world.iter_entities() {
            let id = entity.id();
            if world.get::<PlayerController>(id).is_some() {
                position = world
                    .get::<Transform>(id)
                    .map(|t| (t.translation.x, t.translation.y));
                break;
            }
        }
        let (x, y) = position.expect("player alive");
        trajectory.push((x, y, state.score, state.outcome.as_str().to_string()));

        if present {
            // Presentation observes the finished tick and writes
            // nothing back: resolve, derive, fire.
            let _ = resolve_sprite(
                &player_values,
                &[walk_clip()],
                Some((256, 32)),
                tick as u64 * 100,
            );
            let cues = cues_for_transition(MatchObservation {
                jump_rising_edge: rising,
                score_before: prev_score,
                score_after: state.score,
                was_win: prev_outcome == MatchOutcome::Win,
                is_win: state.outcome == MatchOutcome::Win,
            });
            for (i, cue) in cues.into_iter().enumerate() {
                let fired = bus.fire(cue, &format!("{cue:?}:{tick}:{i}"), tick as u64);
                assert_ne!(
                    fired,
                    CueFire::DuplicateIgnored,
                    "one shot per observed event"
                );
                counts[AudioCue::ALL.iter().position(|c| *c == cue).unwrap()] += 1;
                if cue == AudioCue::Pickup {
                    let _ = pickup_effect_for(&resolve_sprite(&player_values, &[], None, 0));
                }
            }
            assert!(bus.is_playable(), "silent bus never blocks play");
        }
        prev_score = state.score;
        prev_outcome = state.outcome;
        if state.outcome.is_terminal() {
            break;
        }
    }
    (trajectory, counts)
}

#[test]
fn presentation_never_changes_trajectory_or_score() {
    let (plain, _) = run_level1(false);
    let (presented, counts) = run_level1(true);
    assert_eq!(
        plain, presented,
        "identical trajectory/score with presentation observing"
    );
    let (_, _, score, outcome) = plain.last().expect("script played");
    assert_eq!(outcome, "win", "level 1 win script still wins");
    assert!(*score > 0);
    assert_eq!(counts[1], *score as usize, "one recogida cue per pickup");
    assert_eq!(
        counts[2], 1,
        "exactly one victoria cue on the win transition"
    );
    assert!(
        counts[0] >= 1,
        "jump cues fired on the script's jumps ({} recorded)",
        counts[0]
    );
}

/// GPU rasterization layer (explicit run only, harness
/// convention): spawn the resolved sprite through the
/// offscreen runner and prove the render changes when the
/// resolved tint changes between captures. Without a wgpu
/// backend capture fails loudly (NOT_RUN), never fabricated.
///
/// Run: `bld rust cargo test -p editor-bevy --test player_presentation -- --ignored --nocapture`
#[test]
#[ignore = "explicit GPU run: bld rust cargo test -p editor-bevy --test player_presentation -- --ignored --nocapture"]
fn offscreen_resolved_sprite_renders_two_tints() {
    use bevy::prelude::*;
    use examples_bevy_harness::{OffscreenOptions, OffscreenRunner};

    let sprite_values = json!({
        "asset": "",
        "color": {"r": 0.9, "g": 0.1, "b": 0.1, "a": 1.0}
    });
    let resolved = resolve_sprite(&sprite_values, &[], None, 0);
    let tint = resolved.tint;
    let assets: BTreeMap<String, editor_model::scene_asset::SceneAssetDocument> = BTreeMap::new();
    let mut runner = OffscreenRunner::with_configurer(
        &assets,
        OffscreenOptions {
            width: 480,
            height: 320,
            ..Default::default()
        },
        move |app| {
            app.add_systems(Startup, move |mut commands: Commands| {
                commands.spawn((
                    Transform::default(),
                    Sprite {
                        color: Color::srgba(tint[0], tint[1], tint[2], tint[3]),
                        custom_size: Some(Vec2::splat(100.0)),
                        ..default()
                    },
                ));
            });
        },
    );

    let dir = scratch_package("offscreen");
    let path_a = dir.join("tint-a.png");
    let path_b = dir.join("tint-b.png");
    runner
        .capture(&path_a)
        .unwrap_or_else(|e| panic!("capture A failed (NOT_RUN if no wgpu backend): {e}"));
    assert_eq!(
        runner.tick_count(),
        0,
        "capture must not advance simulation"
    );

    // Second instant: same resolution route, different tint.
    let resolved_b = resolve_sprite(
        &json!({"asset": "", "color": {"r": 0.1, "g": 0.9, "b": 0.1, "a": 1.0}}),
        &[],
        None,
        0,
    );
    {
        let world = runner.world_mut();
        let ids: Vec<_> = world.iter_entities().map(|e| e.id()).collect();
        for id in ids {
            if let Some(mut sprite) = world.get_mut::<Sprite>(id) {
                sprite.color = Color::srgba(
                    resolved_b.tint[0],
                    resolved_b.tint[1],
                    resolved_b.tint[2],
                    resolved_b.tint[3],
                );
            }
        }
    }
    runner
        .capture(&path_b)
        .unwrap_or_else(|e| panic!("capture B failed (NOT_RUN if no wgpu backend): {e}"));

    let bytes_a = std::fs::read(&path_a).unwrap();
    let bytes_b = std::fs::read(&path_b).unwrap();
    assert!(
        !bytes_a.is_empty() && !bytes_b.is_empty(),
        "real PNGs written"
    );
    assert_ne!(
        bytes_a, bytes_b,
        "resolved tint change is visible in the raster"
    );
    eprintln!(
        "offscreen tint captures: a={}B b={}B (paths under {})",
        bytes_a.len(),
        bytes_b.len(),
        dir.display()
    );
    std::fs::remove_dir_all(&dir).ok();
}
