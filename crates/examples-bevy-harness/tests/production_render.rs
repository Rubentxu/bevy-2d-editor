//! Integration test (TASK-198): production offscreen render —
//! real textures, tick-advanced animation, and an executed
//! compiled export rendered through the same offscreen path.
//!
//! Marked `#[ignore]` like the sibling harness tests so the
//! default `cargo test` run does not pay the Bevy-render
//! compile/GPU cost. Run explicitly (the only supported way —
//! with `bld`, never bare):
//!
//! ```text
//! bld rust cargo test -p examples-bevy-harness --test production_render -- --ignored --nocapture
//! ```
//!
//! What this proves (AC1):
//!
//! 1. **Real texture + animation (loader profile).** A scene
//!    document authored in-test binds `editor.Sprite2D.asset` to
//!    a real PNG atlas (64×32: left half red, right half blue,
//!    written to a temp dir by this test) under the runner's
//!    declared `texture_root`, plus a looping `walk` clip
//!    (32×32 frames, 100 ms each — exactly one tick). Captures
//!    at tick 0 / tick 1 / tick 2 show frame 0 (red), frame 1
//!    (blue), frame 0 again (loop wrap) while the entity's
//!    `Transform` never moves: the frames differ by the
//!    *animated content*, not by gameplay motion. The pixels
//!    come from decoded texels (sprite tint is white), not from
//!    color quads. Tick count is asserted after every capture:
//!    capturing advances no simulation.
//! 2. **Executed export equivalence (BSN profile, TASK-190/B04).**
//!    The committed generated BSN spawns for `platformer-minimal`
//!    (`bsn_generated`) are compiled into this harness, executed
//!    under the shared gameplay bundle with the same ticks as
//!    the loader profile, and rendered offscreen. State
//!    equivalence is asserted via `snapshot_scene` at
//!    `POSITION_TOLERANCE`; the two PNGs must then match within
//!    `EXPORT_*` tolerances. The BSN spawner mirrors the
//!    loader's `BTreeMap` spawn order so sprite draw order over
//!    shared-origin overlaps is the same in both profiles.
//! 3. **Executed `export_rust_source` scene (TASK-61).** The
//!    minimal generated `ScenePlugin` (`scene_generated`, the
//!    artefact `export_minimal` compiles/executes state-wise)
//!    is additionally run under this renderer with its stub
//!    image served from a temp asset folder by a loader
//!    returning a real pixel-bearing `Image`; the capture must contain the
//!    tinted sprite content and the generated transform/anchor/
//!    size state. (Pixel equivalence against a loader-rendered
//!    twin is NOT claimed for this artefact: the loader drops
//!    neither anchor (TASK-198) nor size here, but the source
//!    scene's image is a stub format, so content presence +
//!    generated state is the honest executed-render claim.)
//!
//! ## Declared visual reference
//!
//! There is no committed harness golden PNG in this repo's
//! conventions (tracked PNGs are docs screenshots, game
//! resources and frontend snapshots — TASK-179's declaration,
//! unchanged) and no windowed "GUI" capture can be produced on
//! this headless machine. The reference is therefore explicit
//! and profile-based: the *same renderer* in the B04 export
//! profile (generated spawns) versus the loader profile, at
//! the same tick — the production equivalence the editor
//! preview/export both build on. It proves offscreen ==
//! exported-artifact rendering; it does not prove equality
//! with the browser/WASM preview rasterizer, which remains
//! NOT_RUN here (no browser in this environment).
//!
//! ## Tolerances (named constants below)
//!
//! - `REPLAY_MAX_DIFF_FRACTION` / `REPLAY_MAX_MEAN_ABS_DIFF`:
//!   TASK-179 replay tolerances, reused for the loop-wrap
//!   same-state comparison (same binary/inputs/machine).
//! - `EXPORT_MAX_DIFF_FRACTION` / `EXPORT_MAX_MEAN_ABS_DIFF`:
//!   same values, applied loader-vs-exported-BSN captures.
//! - `MIN_ANIMATED_FRAME_PIXELS`: a 32×32 frame has 1024 px;
//!   ≥700 of pure frame color (allowing AA edges) proves the
//!   texel frame is on screen; the other frame's color ≤100
//!   proves it is not.
//! - `MIN_TINTED_PIXELS` (Hero): the scaled/rotated 100×100
//!   quad has ~10_000 px before frame clipping; ≥1000 tinted
//!   pixels is far above spill and far below the real quad.
//!
//! If no usable wgpu backend exists, capture fails with the
//! runner's timeout error and this test FAILS with that
//! message — the honest NOT_RUN declaration; no synthetic
//! image is ever substituted. PNGs are temp-dir artifacts,
//! deleted at the end of a passing run.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use bevy::asset::AssetApp;
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::scene::ScenePlugin as BevyScenePlugin;
use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::offscreen::ProductionAnimation;
use examples_bevy_harness::{
    OffscreenOptions, OffscreenRunner, POSITION_TOLERANCE, TickInput,
    insert_missing_gameplay_markers, snapshot_scene, spawn_platformer_minimal_enemy,
    spawn_platformer_minimal_ground, spawn_platformer_minimal_pickup,
    spawn_platformer_minimal_player,
};

/// Replay (same-state) max differing-pixel fraction (TASK-179).
const REPLAY_MAX_DIFF_FRACTION: f64 = 0.002;
/// Replay max mean absolute per-channel difference (TASK-179).
const REPLAY_MAX_MEAN_ABS_DIFF: f64 = 2.0;
/// Loader-vs-export captures: max differing-pixel fraction.
const EXPORT_MAX_DIFF_FRACTION: f64 = 0.002;
/// Loader-vs-export captures: max mean abs per-channel diff.
const EXPORT_MAX_MEAN_ABS_DIFF: f64 = 2.0;
/// Pure frame-color pixels proving an animated frame is shown.
const MIN_ANIMATED_FRAME_PIXELS: usize = 700;
/// Cross-frame color pixels allowed (AA/edge spill only).
const MAX_CROSS_FRAME_PIXELS: usize = 100;
/// Tinted Hero pixels proving the executed export rendered.
const MIN_TINTED_PIXELS: usize = 1000;
/// Sprite-color pixels proving a sample quad rendered (TASK-179).
const MIN_SPRITE_PIXELS: usize = 500;
/// Per-channel tolerance for sprite-color classification.
const COLOR_CHANNEL_TOLERANCE: u8 = 48;
/// Lower bound on a real scene PNG (flat frames compress tiny).
const MIN_PNG_BYTES: u64 = 1_024;

const PLAYER_RGB: [u8; 3] = [51, 102, 230];
const ENEMY_RGB: [u8; 3] = [230, 51, 51];
const GROUND_RGB: [u8; 3] = [77, 153, 77];
const CLEAR_RGB: [u8; 3] = [20, 20, 31];
const NAMED_COLORS: [(&str, [u8; 3]); 4] = [
    ("player-blue", PLAYER_RGB),
    ("enemy-red", ENEMY_RGB),
    ("ground-green", GROUND_RGB),
    ("clear", CLEAR_RGB),
];

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("task198-production-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

struct DecodedPng {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

fn decode_png(path: &Path) -> DecodedPng {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("read PNG {}: {e}", path.display()));
    assert!(
        bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "{} is not a PNG",
        path.display()
    );
    assert!(
        (bytes.len() as u64) >= MIN_PNG_BYTES,
        "{} suspiciously small ({} bytes): likely a flat/blank frame",
        path.display(),
        bytes.len()
    );
    let img = image::open(path)
        .unwrap_or_else(|e| panic!("decode PNG {}: {e}", path.display()))
        .to_rgb8();
    let (width, height) = (img.width(), img.height());
    DecodedPng {
        width,
        height,
        rgb: img.into_raw(),
    }
}

/// (differing-pixel fraction, mean absolute per-channel diff) —
/// TASK-179 metric, reused unchanged.
fn compare(a: &DecodedPng, b: &DecodedPng) -> (f64, f64) {
    assert_eq!((a.width, a.height), (b.width, b.height), "size mismatch");
    let mut diff_px = 0usize;
    let mut abs_sum = 0u64;
    for (pa, pb) in a.rgb.chunks_exact(3).zip(b.rgb.chunks_exact(3)) {
        let mut differs = false;
        for c in 0..3 {
            let d = pa[c].abs_diff(pb[c]);
            abs_sum += u64::from(d);
            if d > 0 {
                differs = true;
            }
        }
        if differs {
            diff_px += 1;
        }
    }
    let pixels = (a.width * a.height) as usize;
    (
        diff_px as f64 / pixels as f64,
        abs_sum as f64 / (pixels * 3) as f64,
    )
}

fn within(px: &[u8], color: [u8; 3]) -> bool {
    (0..3).all(|c| px[c].abs_diff(color[c]) <= COLOR_CHANNEL_TOLERANCE)
}

fn nearest(px: &[u8]) -> Option<&'static str> {
    let mut best: Option<(&str, u8)> = None;
    for (name, color) in NAMED_COLORS {
        let d = (0..3).map(|c| px[c].abs_diff(color[c])).max().unwrap();
        if best.is_none() || d < best.unwrap().1 {
            best = Some((name, d));
        }
    }
    best.map(|(name, _)| name)
}

fn count_color(img: &DecodedPng, name: &str) -> usize {
    let target = NAMED_COLORS.iter().find(|(n, _)| *n == name).unwrap().1;
    img.rgb
        .chunks_exact(3)
        .filter(|px| nearest(px) == Some(name) && within(px, target))
        .count()
}

/// Count near-pure red / near-pure blue frame texels (part 1).
fn count_frame_color(img: &DecodedPng, red: bool) -> usize {
    img.rgb
        .chunks_exact(3)
        .filter(|px| {
            if red {
                px[0] > 180 && px[1] < 90 && px[2] < 90
            } else {
                px[2] > 180 && px[0] < 90 && px[1] < 90
            }
        })
        .count()
}

fn find_named(world: &World, name: &str) -> Entity {
    world
        .iter_entities()
        .find_map(|e| {
            let e = e.id();
            (world.get::<Name>(e).map(|n| n.as_str()) == Some(name)).then_some(e)
        })
        .unwrap_or_else(|| panic!("entity {name} must exist"))
}

fn sample_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples")
        .join("platformer-minimal")
}

fn load_sample_assets() -> BTreeMap<String, SceneAssetDocument> {
    let dir = sample_dir();
    let mut assets_by_path: BTreeMap<String, SceneAssetDocument> = BTreeMap::new();
    for (logical_path, rel) in [
        (
            "characters/player",
            "scene-assets/characters/player.actor.json",
        ),
        (
            "characters/enemy",
            "scene-assets/characters/enemy.actor.json",
        ),
        (
            "environment/ground",
            "scene-assets/environment/ground.fragment.json",
        ),
        ("effects/pickup", "scene-assets/effects/pickup.actor.json"),
    ] {
        let abs = dir.join(rel);
        let raw =
            fs::read_to_string(&abs).unwrap_or_else(|e| panic!("read {}: {e}", abs.display()));
        let doc: SceneAssetDocument =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {e}", abs.display()));
        assets_by_path.insert(logical_path.to_string(), doc);
    }
    assets_by_path
}

/// Part 1 scene: static Hero, real atlas texture, looping 2-frame
/// clip at exactly one frame per tick (100 ms == default tick).
fn animated_scene_doc() -> SceneAssetDocument {
    serde_json::from_str(
        r#"{
            "asset_id": "asset_anim_hero",
            "logical_path": "characters/anim-hero",
            "role": "actor",
            "version": 1,
            "metadata": {},
            "entities": [{
                "local_id": "ent_hero",
                "local_path": "root/Hero",
                "name": "Hero",
                "components": [
                    {"type_id": "editor.Name", "values": {"name": "Hero"}},
                    {"type_id": "editor.Transform2D", "values": {
                        "translation": {"x": 0.0, "y": 0.0},
                        "rotation": 0.0,
                        "scale": {"x": 1.0, "y": 1.0}
                    }},
                    {"type_id": "editor.Sprite2D", "values": {
                        "asset": "atlas.png",
                        "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0},
                        "anchor": "Center",
                        "clip": "walk"
                    }},
                    {"type_id": "editor.Visible", "values": {"visible": true}}
                ],
                "extension_data": {}
            }],
            "relationships": [],
            "exposed_properties": [],
            "extension_data": {
                "animation_clips": [{
                    "name": "walk",
                    "atlas": "atlas.png",
                    "frames": [
                        {"x": 0, "y": 0, "w": 32, "h": 32},
                        {"x": 32, "y": 0, "w": 32, "h": 32}
                    ],
                    "frame_duration_ms": 100,
                    "loop": true
                }]
            }
        }"#,
    )
    .expect("authored animated scene doc must parse")
}

/// Write the 64×32 atlas: left 32×32 pure red, right 32×32 pure blue.
fn write_atlas(dir: &Path) {
    let mut atlas = image::RgbaImage::new(64, 32);
    for (x, _y, px) in atlas.enumerate_pixels_mut() {
        *px = if x < 32 {
            image::Rgba([255, 0, 0, 255])
        } else {
            image::Rgba([0, 0, 255, 255])
        };
    }
    atlas
        .save(dir.join("atlas.png"))
        .expect("write atlas fixture PNG");
}

fn hero_frame_index(runner: &OffscreenRunner) -> usize {
    let world = runner.world();
    let hero = find_named(world, "Hero");
    let anim = world
        .get::<ProductionAnimation>(hero)
        .expect("Hero must carry ProductionAnimation from its clip binding");
    assert_eq!(anim.clip_name, "walk");
    assert_eq!(
        world
            .get::<Transform>(hero)
            .expect("Hero transform")
            .translation,
        Vec3::ZERO,
        "animated hero must never translate (content-only change)"
    );
    anim.frame_index
}

/// Stub loader returning a real 4×4 opaque-white `Image` for
/// `.stubimg` (part 3; mirrors `export_minimal`'s device but with
/// pixel data so the sprite actually rasterizes).
#[derive(TypePath, Default)]
struct WhiteStubLoader;

impl AssetLoader for WhiteStubLoader {
    type Asset = Image;
    type Error = std::io::Error;
    type Settings = ();

    async fn load(
        &self,
        _reader: &mut dyn Reader,
        _settings: &Self::Settings,
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut image = Image::default();
        image.data = Some(vec![255u8, 255, 255, 255].repeat(16));
        image.texture_descriptor.size = bevy::render::render_resource::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        };
        image.texture_descriptor.format = TextureFormat::Rgba8UnormSrgb;
        Ok(image)
    }

    fn extensions(&self) -> &[&str] {
        &["stubimg"]
    }
}

/// BSN spawns in the loader's `BTreeMap` logical-path order
/// (enemy, player, pickup, ground) so draw order over the
/// shared-origin overlaps matches the loader profile.
fn spawn_all_bsn_loader_order(mut commands: Commands) {
    spawn_platformer_minimal_enemy(commands.reborrow());
    spawn_platformer_minimal_player(commands.reborrow());
    spawn_platformer_minimal_pickup(commands.reborrow());
    spawn_platformer_minimal_ground(commands);
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test production_render -- --ignored --nocapture"]
fn production_texture_animation_and_executed_export_render() {
    let dir = scratch_dir();
    let result = production_test_body(&dir);
    if result.is_ok() {
        let _ = fs::remove_dir_all(&dir);
    }
    result.unwrap();
}

fn production_test_body(dir: &Path) -> Result<(), String> {
    // ── Part 1: real texture + tick-advanced animation ─────────
    write_atlas(dir);
    let mut anim_assets: BTreeMap<String, SceneAssetDocument> = BTreeMap::new();
    anim_assets.insert("characters/anim-hero".to_string(), animated_scene_doc());
    let mut anim = OffscreenRunner::with_options(
        &anim_assets,
        OffscreenOptions {
            width: 240,
            height: 160,
            texture_root: Some(dir.to_path_buf()),
            ..Default::default()
        },
    );
    assert_eq!(hero_frame_index(&anim), 0, "poster frame at construction");
    let path_t0 = dir.join("anim-t0.png");
    anim.capture(&path_t0)
        .map_err(|e| format!("capture t0 failed (NOT_RUN if no wgpu backend): {e}"))?;
    assert_eq!(anim.tick_count(), 0, "capture must not advance ticks");
    let img_t0 = decode_png(&path_t0);
    assert_eq!((img_t0.width, img_t0.height), (240, 160));
    let (red0, blue0) = (
        count_frame_color(&img_t0, true),
        count_frame_color(&img_t0, false),
    );
    eprintln!("anim t0 (frame0): red={red0} blue={blue0}");
    assert!(
        red0 >= MIN_ANIMATED_FRAME_PIXELS,
        "frame0 red texels missing: {red0}"
    );
    assert!(
        blue0 <= MAX_CROSS_FRAME_PIXELS,
        "frame1 blue leaked into t0: {blue0}"
    );

    anim.tick(TickInput::NONE);
    assert_eq!(
        hero_frame_index(&anim),
        1,
        "one tick = one frame (100 ms clip)"
    );
    let path_t1 = dir.join("anim-t1.png");
    anim.capture(&path_t1)
        .map_err(|e| format!("capture t1 failed: {e}"))?;
    assert_eq!(anim.tick_count(), 1, "capture must not advance ticks");
    let img_t1 = decode_png(&path_t1);
    let (red1, blue1) = (
        count_frame_color(&img_t1, true),
        count_frame_color(&img_t1, false),
    );
    eprintln!("anim t1 (frame1): red={red1} blue={blue1}");
    assert!(
        blue1 >= MIN_ANIMATED_FRAME_PIXELS,
        "frame1 blue texels missing: {blue1}"
    );
    assert!(
        red1 <= MAX_CROSS_FRAME_PIXELS,
        "frame0 red leaked into t1: {red1}"
    );

    anim.tick(TickInput::NONE);
    assert_eq!(hero_frame_index(&anim), 0, "looping clip wraps to frame0");
    let path_t2 = dir.join("anim-t2.png");
    anim.capture(&path_t2)
        .map_err(|e| format!("capture t2 failed: {e}"))?;
    let img_t2 = decode_png(&path_t2);
    let (red2, blue2) = (
        count_frame_color(&img_t2, true),
        count_frame_color(&img_t2, false),
    );
    eprintln!("anim t2 (wrapped): red={red2} blue={blue2}");
    assert!(red2 >= MIN_ANIMATED_FRAME_PIXELS && blue2 <= MAX_CROSS_FRAME_PIXELS);
    let (wrap_frac, wrap_mean) = compare(&img_t0, &img_t2);
    eprintln!("anim wrap replay: diff_fraction={wrap_frac:.5} mean_abs_diff={wrap_mean:.3}");
    assert!(
        wrap_frac <= REPLAY_MAX_DIFF_FRACTION && wrap_mean <= REPLAY_MAX_MEAN_ABS_DIFF,
        "wrapped frame diverged from t0: frac={wrap_frac:.5} mean={wrap_mean:.3}"
    );
    drop(anim);

    // ── Part 2: executed BSN export vs loader, same ticks ──────
    let assets = load_sample_assets();
    let mut scenario = vec![TickInput::NONE];
    scenario.extend([TickInput::RIGHT; 8]);

    let mut loader = OffscreenRunner::with_options(&assets, Default::default());
    loader.run(&scenario);
    let loader_snapshot = snapshot_scene(loader.world());
    let path_loader = dir.join("platformer-loader.png");
    loader
        .capture(&path_loader)
        .map_err(|e| format!("loader capture failed (NOT_RUN if no wgpu backend): {e}"))?;
    assert_eq!(loader.tick_count(), 9, "capture must not advance ticks");
    let img_loader = decode_png(&path_loader);
    for color in ["player-blue", "enemy-red", "ground-green"] {
        let n = count_color(&img_loader, color);
        assert!(n >= MIN_SPRITE_PIXELS, "loader frame: {color} only {n}px");
    }
    drop(loader);

    let mut exported =
        OffscreenRunner::with_configurer(&BTreeMap::new(), Default::default(), |app: &mut App| {
            app.add_plugins(BevyScenePlugin);
            app.add_systems(Startup, spawn_all_bsn_loader_order);
        });
    insert_missing_gameplay_markers(exported.world_mut());
    exported.run(&scenario);
    let export_snapshot = snapshot_scene(exported.world());
    loader_snapshot
        .compare(&export_snapshot, POSITION_TOLERANCE)
        .map_err(|e| format!("export state equivalence failed: {e}"))?;
    eprintln!("export state equivalence: PASS within POSITION_TOLERANCE");
    let path_export = dir.join("platformer-export.png");
    exported
        .capture(&path_export)
        .map_err(|e| format!("export capture failed: {e}"))?;
    assert_eq!(exported.tick_count(), 9, "capture must not advance ticks");
    let img_export = decode_png(&path_export);
    for color in ["player-blue", "enemy-red", "ground-green"] {
        let n = count_color(&img_export, color);
        assert!(n >= MIN_SPRITE_PIXELS, "export frame: {color} only {n}px");
    }
    let (export_frac, export_mean) = compare(&img_loader, &img_export);
    eprintln!(
        "loader vs executed-export render: diff_fraction={export_frac:.5} mean_abs_diff={export_mean:.3}"
    );
    if export_frac > EXPORT_MAX_DIFF_FRACTION || export_mean > EXPORT_MAX_MEAN_ABS_DIFF {
        return Err(format!(
            "export render diverged from loader render beyond tolerances: \
             frac={export_frac:.5} (>{EXPORT_MAX_DIFF_FRACTION}) \
             mean={export_mean:.3} (>{EXPORT_MAX_MEAN_ABS_DIFF})"
        ));
    }
    drop(exported);

    // ── Part 3: export_rust_source Hero executed + rendered ────
    // The generated spawner loads `icon.stubimg` through the
    // AssetServer; serve it from the temp dir as the declared
    // asset folder (a configurer-registered default source would
    // be rejected: Bevy requires it before `AssetPlugin`).
    fs::write(dir.join("icon.stubimg"), b"stub-image-bytes")
        .map_err(|e| format!("write hero stub asset: {e}"))?;
    use examples_bevy_harness::scene_generated::ScenePlugin as GeneratedScenePlugin;
    let mut hero = OffscreenRunner::with_configurer(
        &BTreeMap::new(),
        OffscreenOptions {
            asset_folder: Some(dir.to_path_buf()),
            ..Default::default()
        },
        |app: &mut App| {
            app.register_asset_loader(WhiteStubLoader);
            app.add_plugins(GeneratedScenePlugin);
        },
    );
    hero.run(&[TickInput::NONE, TickInput::NONE]);
    {
        let world = hero.world();
        let hero_entity = find_named(world, "Hero");
        let sprite = world
            .get::<Sprite>(hero_entity)
            .expect("generated Hero must carry Sprite");
        assert_eq!(sprite.custom_size, Some(Vec2::splat(100.0)));
        let anchor = world
            .get::<bevy::sprite::Anchor>(hero_entity)
            .expect("generated Hero must carry Anchor");
        assert_eq!(
            (anchor.x, anchor.y),
            (0.0, -0.5),
            "generated BottomCenter anchor"
        );
        let transform = world.get::<Transform>(hero_entity).expect("Hero transform");
        assert_eq!(transform.translation, Vec3::new(120.0, -40.0, 0.0));
        assert_eq!(transform.scale, Vec3::new(2.0, 0.5, 1.0));
    }
    let path_hero = dir.join("hero-export.png");
    hero.capture(&path_hero)
        .map_err(|e| format!("hero export capture failed: {e}"))?;
    let img_hero = decode_png(&path_hero);
    let tinted = count_color(&img_hero, "player-blue");
    eprintln!("hero export render: tinted blue px={tinted}");
    assert!(
        tinted >= MIN_TINTED_PIXELS,
        "executed export_rust_source Hero did not render its tinted sprite: {tinted}px"
    );
    drop(hero);
    Ok(())
}
