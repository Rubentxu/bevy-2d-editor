//! Offscreen Bevy rendering: real pixels, no window (TASK-179).
//!
//! [`OffscreenRunner`] builds the same `App` the headless witness
//! uses ([`crate::HeadlessRunner`]: `MinimalPlugins` + `InputPlugin`,
//! the same gameplay plugins, the same manual fixed-step clock, the
//! same [`crate::spawn_all_assets`] loader over the same
//! `platformer-minimal` scene JSON) and adds exactly the presentation
//! layer the headless runner omits:
//!
//! - `AssetPlugin` (required: `RenderPlugin::build` reads the
//!   `AssetServer` resource),
//! - `RenderPlugin` (wgpu device creation implicitly, like every
//!   Bevy render app) — but **no `WinitPlugin` and no
//!   `WindowPlugin`**, so no window, surface or event loop is ever
//!   created; the runner drives `App::update()` manually exactly
//!   like the headless runner. The window *messages* the render
//!   stack reads are registered directly (mirroring
//!   `WindowPlugin::build`), as are the empty picking message/
//!   `RayMap` the sprite picking backend reads — registrations,
//!   not windows: nothing sends those messages.
//! - The presentation-only subset of `DefaultPlugins` the 2D
//!   render stack reads at build/finish time, in the same
//!   relative order: `TransformPlugin`, `ImagePlugin`,
//!   `MeshPlugin`, `bevy_camera::CameraPlugin`,
//!   `CorePipelinePlugin`, `PostProcessPlugin`, `SpritePlugin`,
//!   `SpriteRenderPlugin`, `TextPlugin` (inert — no text in the
//!   harness scene), plus `LogPlugin` so wgpu/Bevy diagnostics
//!   are never silently dropped. `app.finish()` + `cleanup()`
//!   run before the first update, as `App::run()` would.
//! - one `Camera2d` whose target is an [`Image`] render target
//!   (`RenderTarget::Image`), never a surface.
//!
//! Captures use Bevy's own screenshot machinery:
//! `Screenshot::image(handle)` targeted at the render-target image,
//! with an observer forwarding `ScreenshotCaptured` to
//! `save_to_disk` (PNG encoding by Bevy's `image` dependency — this
//! crate adds no image dependency of its own). A second observer
//! mirrors the latest captured frame into a [`LatestFrame`]
//! resource so the runner can (a) wait deterministically for the
//! asynchronous GPU readback instead of sleeping or guessing frame
//! counts, and (b) detect the clear-color-only frames produced
//! while sprite pipelines are still compiling, retrying until a
//! real scene frame arrives.
//!
//! Simulation ticks and render-only frames are kept strictly
//! apart: a capture runs zero-duration manual-clock updates, which
//! advance rendering (extraction, pipeline compilation, screenshot
//! readback) without advancing gameplay — the same zero-delta
//! warm-up trick [`crate::HeadlessRunner`] uses at construction.
//! Capturing therefore never changes the simulated state.
//!
//! Presentation sizing mirrors the windowed preview
//! (`editor_bevy::preview_runtime::build_sprite_from_values`): the
//! harness loader spawns color-only sprites (`custom_size: None`,
//! no image data — the sample assets declare `asset: ""`), so the
//! runner substitutes the preview's empty-asset 100×100 color quad
//! for sprites without a size. Colors, transforms, anchors and
//! gameplay components stay exactly as the loader spawned them
//! (TASK-198: the loader now also translates the authored
//! `anchor`, as preview/BSN construction always did).
//!
//! TASK-198 production presentation, on the same runner:
//! - **Real textures**: when [`OffscreenOptions::texture_root`] is
//!   set, a non-empty `editor.Sprite2D.asset` (PNG) under that root
//!   is decoded (the `image` crate, png feature) into a Bevy
//!   `Image` asset and assigned to the sprite at natural size —
//!   the same `Assets<Image>` insertion the preview's resolver
//!   performs, without the preview's project-store/WASM path.
//!   Missing root/file keeps the declared 100×100 color quad.
//! - **Animation clips**: scene-level `animation_clips`
//!   (`extension_data`, editor-model `AnimationClip`) bound via
//!   `Sprite2D.clip` (auto-play unless `clip_auto_play: false`,
//!   preview semantics) spawn a [`ProductionAnimation`] holding
//!   frame 0 as poster; `advance_production_animations` advances
//!   `Sprite.rect` by the fixed tick delta (`Time::delta`), so
//!   each simulation tick can move the clip to its next frame
//!   while zero-duration captures never advance it. Markers and
//!   playback intents (preview/JS surface) are out of scope here.
//! - **Export spawners**: [`OffscreenRunner::with_configurer`]
//!   lets a caller add plugins/asset wiring/`Startup` spawn
//!   systems (e.g. compiled generated spawns) before
//!   `finish()`/`cleanup()`, so exported artefacts render through
//!   this same renderer/camera instead of a second one.
//!
//! ## Limits
//!
//! - One fixed camera at the world origin (the harness scene has
//!   no camera entity; the preview spawns a bare `Camera2d` too).
//!   "Region" capture is the Bevy camera viewport
//!   (`Camera.viewport`): the scene renders into a sub-rect of the
//!   same target texture (sub-camera view; outside the rect the
//!   previous frame is retained) — no second camera system is
//!   invented.
//! - Requires a usable wgpu backend (Vulkan/Metal/DX12, GPU or
//!   software rasterizer such as `llvmpipe`). With no backend the
//!   device future never resolves, no screenshot ever fires, and
//!   [`OffscreenRunner::capture`] returns an error after
//!   [`MAX_CAPTURE_FRAMES`] render-only updates — callers must
//!   surface that as NOT_RUN with the wgpu/Bevy log lines, never as
//!   a synthetic image. This module never fabricates pixels.
//! - Screenshot/mastering stays in-memory + PNG on disk; visual
//!   comparison/tolerances live in the integration tests
//!   (`tests/offscreen_render.rs`, `tests/production_render.rs`).
//! - Textures resolve PNG only, from the explicit
//!   `texture_root`, at construction time (no hot reload, no
//!   project store); a `clip_auto_play: false` binding keeps its
//!   authored sprite and never advances (preview semantics).

use bevy::asset::AssetPlugin;
use bevy::camera::{
    Camera, CameraPlugin, ClearColorConfig, ImageRenderTarget, RenderTarget, Viewport,
};
use bevy::core_pipeline::CorePipelinePlugin;
use bevy::ecs::system::RunSystemOnce;
use bevy::image::{Image, ImagePlugin};
use bevy::input::InputPlugin;
use bevy::mesh::MeshPlugin;
use bevy::post_process::PostProcessPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::TextureFormat;
use bevy::render::settings::{Backends, WgpuSettings};
use bevy::render::view::window::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::sprite::SpritePlugin;
use bevy::sprite_render::SpriteRenderPlugin;
use bevy::text::TextPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::transform::TransformPlugin;
use bevy::window::{
    AppLifecycle, CursorEntered, CursorLeft, CursorMoved, FileDragAndDrop, Ime, RequestRedraw,
    WindowBackendScaleFactorChanged, WindowCloseRequested, WindowClosed, WindowClosing,
    WindowCreated, WindowDestroyed, WindowEvent, WindowFocused, WindowMoved, WindowOccluded,
    WindowResized, WindowScaleFactorChanged, WindowThemeChanged,
};
use editor_model::animation_clip::{AnimationClip, AtlasRect};
use editor_model::scene_asset::SceneAssetDocument;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::add_gameplay_plugins;
use crate::headless::TickInput;
use crate::spawn_all_assets;

/// Default offscreen target size: small on purpose (render is the
/// heaviest verification in this crate; the harness scene spans
/// +/-240 world units horizontally, so 480x320 at the origin camera
/// frames every sample entity with margin).
pub const DEFAULT_CAPTURE_WIDTH: u32 = 480;
pub const DEFAULT_CAPTURE_HEIGHT: u32 = 320;

/// Color-quad size substituted for size-less loader sprites,
/// mirroring the preview's empty-asset fallback (see module docs).
pub const SPRITE_QUAD_SIZE: f32 = 100.0;

/// Upper bound of render-only (zero-duration) `App::update()` calls
/// spent waiting for one screenshot readback. Covers wgpu device
/// creation (async task) plus first-frame pipeline compilation on
/// software rasterizers, which is the slow path. Exceeding it means
/// the renderer never produced a frame (no usable backend): the
/// capture fails loudly instead of hanging.
pub const MAX_CAPTURE_FRAMES: u64 = 600;

/// Screenshot attempts per capture. A captured frame containing a
/// single distinct color means the sprite pipeline was not ready
/// yet (Bevy renders only the clear color on such frames); the
/// capture retries instead of accepting a blank "render".
const MAX_CAPTURE_ATTEMPTS: usize = 8;

/// Construction options for [`OffscreenRunner`].
#[derive(Debug, Clone)]
pub struct OffscreenOptions {
    /// Render-target width in pixels.
    pub width: u32,
    /// Render-target height in pixels.
    pub height: u32,
    /// Fixed simulation tick duration in seconds (default matches
    /// [`crate::DEFAULT_TICK_DT_SECS`]).
    pub tick_dt_secs: f32,
    /// Camera clear color as linear-ish sRGB components via
    /// [`Color::srgb`]; also the offscreen target's initial fill.
    pub clear_color: Color,
    /// TASK-198: directory that non-empty `editor.Sprite2D.asset`
    /// PNG references resolve against (absolute asset paths also
    /// work). `None` (default) keeps the TASK-179 behavior: every
    /// size-less sprite becomes the preview's 100×100 color quad.
    pub texture_root: Option<PathBuf>,
    /// TASK-198: Bevy asset folder for `AssetServer` loads issued
    /// by `with_configurer` spawners (e.g. generated export code
    /// loading its sprite images). `None` keeps Bevy's default
    /// `assets/` folder. Must be set here rather than via a
    /// configurer-registered asset source: Bevy requires the
    /// default source to be registered before `AssetPlugin`.
    pub asset_folder: Option<PathBuf>,
}

impl Default for OffscreenOptions {
    fn default() -> Self {
        Self {
            width: DEFAULT_CAPTURE_WIDTH,
            height: DEFAULT_CAPTURE_HEIGHT,
            tick_dt_secs: crate::DEFAULT_TICK_DT_SECS,
            // Dark blue-grey: distinct from every sample sprite
            // color (blue player, red enemy, green ground, yellow
            // pickup) so background/sprite classification in tests
            // is unambiguous.
            clear_color: Color::srgb(0.08, 0.08, 0.12),
            texture_root: None,
            asset_folder: None,
        }
    }
}

/// Tick-driven production animation state (TASK-198).
///
/// Inserted at construction for sprites whose `editor.Sprite2D`
/// values bind an auto-play clip defined in the scene assets'
/// `extension_data.animation_clips`; [`advance_production_animations`]
/// advances it by the fixed tick delta and swaps `Sprite.rect`
/// (the same rect-swap mechanism the preview playback and the
/// generated export `advance_animations` use). Ephemeral only —
/// never written back to the scene documents.
#[derive(Component, Debug, Clone)]
pub struct ProductionAnimation {
    /// Bound clip name (`Sprite2D.clip`).
    pub clip_name: String,
    /// Atlas frame rectangles (top-left origin, pixels).
    pub frames: Vec<AtlasRect>,
    /// Milliseconds each frame stays visible.
    pub frame_duration_ms: u32,
    /// Whether playback wraps to frame 0 after the last frame.
    pub loop_: bool,
    /// Playback clock in milliseconds since clip start.
    pub elapsed_ms: f64,
    /// Currently displayed frame (`frames[frame_index]`).
    pub frame_index: usize,
}

/// Advance every [`ProductionAnimation`] by this update's `Time`
/// delta and swap the sprite rects. Zero-duration render-only
/// updates (captures) have a zero delta and advance nothing.
fn advance_production_animations(
    time: Res<Time>,
    mut query: Query<(&mut ProductionAnimation, &mut Sprite)>,
) {
    let delta_ms = time.delta_secs_f64() * 1000.0;
    if delta_ms <= 0.0 {
        return;
    }
    for (mut anim, mut sprite) in &mut query {
        if anim.frames.is_empty() || anim.frame_duration_ms == 0 {
            continue;
        }
        anim.elapsed_ms += delta_ms;
        let advanced = (anim.elapsed_ms / f64::from(anim.frame_duration_ms)) as usize;
        anim.frame_index = if anim.loop_ {
            advanced % anim.frames.len()
        } else {
            advanced.min(anim.frames.len() - 1)
        };
        sprite.rect = Some(atlas_rect_to_sprite_rect(anim.frames[anim.frame_index]));
    }
}

/// Authored atlas rect (top-left origin) → Bevy sprite rect.
fn atlas_rect_to_sprite_rect(rect: AtlasRect) -> Rect {
    Rect::new(
        rect.x as f32,
        rect.y as f32,
        (rect.x + rect.w) as f32,
        (rect.y + rect.h) as f32,
    )
}

/// Physical-pixel sub-rectangle of the render target, mapped to
/// `Camera.viewport` (`physical_position`/`physical_size`).
/// Coordinates are Bevy viewport physical pixels relative to the
/// target; callers should not assume an image-row origin — Bevy
/// owns the mapping to the GPU viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// What one successful capture produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureReport {
    /// PNG path written to disk.
    pub path: PathBuf,
    /// Render-target dimensions in pixels.
    pub width: u32,
    /// Render-target dimensions in pixels.
    pub height: u32,
    /// Render-only updates spent waiting for this capture
    /// (device/pipeline warm-up included on the first capture).
    pub frames_waited: u64,
}

/// Latest screenshot frame mirrored from `ScreenshotCaptured`, used
/// for readiness detection (see module docs). `sequence` increments
/// per captured frame so the capture loop can wait for *a new*
/// frame instead of a stale one.
#[derive(Debug, Default, Resource)]
struct LatestFrame {
    sequence: u64,
    /// RGBA8 pixels, row-major, `width * height * 4` bytes.
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

/// Offscreen runner: the headless scene/simulation plus a real
/// Bevy renderer writing to an image target with no window.
pub struct OffscreenRunner {
    app: App,
    tick_dt: Duration,
    width: u32,
    height: u32,
    target: Handle<Image>,
    camera: Entity,
    tick_count: u64,
    /// Path the single `save_to_disk` observer writes to next;
    /// set immediately before spawning each `Screenshot`.
    pending_path: Arc<Mutex<Option<PathBuf>>>,
}

impl OffscreenRunner {
    /// Build with [`OffscreenOptions`] (defaults via `..default()`).
    ///
    /// Plugin order matters: `AssetPlugin` before `RenderPlugin`
    /// (`RenderPlugin::build` clones the `AssetServer` resource).
    /// The scene is spawned through the same loader as the
    /// headless runner, then presentation sizing (module docs) is
    /// applied, then the camera spawns. One zero-duration warm-up
    /// update mirrors `HeadlessRunner` construction (establishes
    /// `Time<Real>` without advancing gameplay). Renderer device
    /// creation is asynchronous in Bevy; readiness is detected
    /// lazily during the first capture, not here.
    pub fn with_options(
        assets_by_path: &BTreeMap<String, SceneAssetDocument>,
        options: OffscreenOptions,
    ) -> Self {
        Self::build_inner(assets_by_path, options, |_| {})
    }

    /// Build like [`Self::with_options`], additionally running
    /// `configure` on the app after the runner's own plugins and
    /// capture observers are registered but before
    /// `finish()`/`cleanup()` (TASK-198). The closure may add
    /// plugins, asset sources/loaders and `Startup` spawn systems
    /// — e.g. compiled generated export code — so the artefact
    /// renders through this same renderer/camera; its `Startup`
    /// systems run on the construction warm-up update. The shared
    /// gameplay bundle is already registered, so configure must
    /// add presentation/spawning only, never a second gameplay
    /// set. Post-construction world fixes (e.g. seeding runtime
    /// markers the generated code does not emit) go through
    /// [`Self::world_mut`]. Passing an empty asset map yields a
    /// spawner-only runner.
    pub fn with_configurer(
        assets_by_path: &BTreeMap<String, SceneAssetDocument>,
        options: OffscreenOptions,
        configure: impl FnOnce(&mut App),
    ) -> Self {
        Self::build_inner(assets_by_path, options, configure)
    }

    fn build_inner(
        assets_by_path: &BTreeMap<String, SceneAssetDocument>,
        options: OffscreenOptions,
        configure: impl FnOnce(&mut App),
    ) -> Self {
        assert!(
            options.width > 0 && options.height > 0,
            "capture size must be non-zero"
        );
        assert!(
            options.tick_dt_secs > 0.0,
            "tick duration must be positive, got {}",
            options.tick_dt_secs
        );
        let tick_dt = Duration::from_secs_f32(options.tick_dt_secs);
        let texture_root = options.texture_root.clone();
        let mut app = App::new();
        // LogPlugin first (as in DefaultPlugins): without a
        // tracing subscriber every Bevy/wgpu warning — including
        // the ones that explain a failed capture — is dropped.
        app.add_plugins(bevy::log::LogPlugin::default());
        app.add_plugins(MinimalPlugins);
        let mut asset_plugin = AssetPlugin::default();
        if let Some(folder) = &options.asset_folder {
            // Bevy 0.20: `file_path` is the default asset root
            // (absolute paths resolve as-is against the loader).
            asset_plugin.file_path = folder.to_string_lossy().into_owned();
        }
        app.add_plugins(asset_plugin);
        app.add_plugins(InputPlugin);
        // Presentation-only plugin subset of `DefaultPlugins`
        // (same relative order): everything the 2D render stack
        // reads at build/finish time, minus window/winit/UI/text/
        // audio — none of which a sprite scene capture needs.
        // TransformPlugin propagates GlobalTransform for sprite
        // extraction (the headless runner reads local Transform
        // directly and never needs it); MeshPlugin creates
        // `Assets<Mesh>` (read by MeshRenderAssetPlugin::finish);
        // SpritePlugin is the main-world sprite system set.
        app.add_plugins(TransformPlugin);
        // Register the window *messages* the render stack reads
        // (camera_system, window render plugin) exactly as
        // WindowPlugin::build does — but without WindowPlugin
        // itself, so no window entity, primary window or winit
        // surface is ever created. Nothing sends these messages;
        // readers simply find empty queues.
        app.add_message::<WindowEvent>()
            .add_message::<WindowResized>()
            .add_message::<WindowCreated>()
            .add_message::<WindowClosing>()
            .add_message::<WindowClosed>()
            .add_message::<WindowCloseRequested>()
            .add_message::<WindowDestroyed>()
            .add_message::<RequestRedraw>()
            .add_message::<CursorMoved>()
            .add_message::<CursorEntered>()
            .add_message::<CursorLeft>()
            .add_message::<Ime>()
            .add_message::<WindowFocused>()
            .add_message::<WindowOccluded>()
            .add_message::<WindowScaleFactorChanged>()
            .add_message::<WindowBackendScaleFactorChanged>()
            .add_message::<FileDragAndDrop>()
            .add_message::<WindowMoved>()
            .add_message::<WindowThemeChanged>()
            .add_message::<AppLifecycle>();
        // SpritePlugin's picking backend writes PointerHits (the
        // message DefaultPickingPlugins would register); register
        // it directly instead of pulling in the picking stack.
        app.add_message::<bevy::picking::backend::PointerHits>();
        // Likewise the (empty) RayMap the sprite picking backend
        // reads; with no pointers it stays empty and picks nothing.
        app.init_resource::<bevy::picking::backend::ray::RayMap>();
        app.add_plugins(RenderPlugin {
            render_creation: WgpuSettings {
                backends: Some(Backends::PRIMARY),
                ..default()
            }
            .into(),
            ..default()
        });
        // ImagePlugin first: it creates `Assets<Image>` (which
        // TonemappingPlugin, inside CorePipelinePlugin, reads at
        // build time) and registers the default image the loader's
        // color-only sprites reference. Then order matters again:
        // Core2dPlugin (inside CorePipelinePlugin) initializes the
        // `DrawFunctions` resources of the 2D render phases in the
        // render world; SpriteRenderPlugin then registers the
        // sprite draw functions into them and panics if missing.
        app.add_plugins(ImagePlugin::default());
        app.add_plugins(MeshPlugin);
        // bevy_camera's CameraPlugin: initializes the ClearColor
        // resource the render world reads (extracted), plus the
        // visibility/projection plugin systems cameras need.
        app.add_plugins(CameraPlugin);
        app.add_plugins((CorePipelinePlugin, PostProcessPlugin));
        app.add_plugins((SpritePlugin, SpriteRenderPlugin));
        // TextPlugin: SpritePlugin's text2d layout system reads
        // the font/text pipeline resources it initializes. The
        // harness scene has no text; the plugin stays inert.
        app.add_plugins(TextPlugin::default());
        // TASK-190: the shared gameplay bundle (single plugin-set
        // definition in `gameplay-runtime`), same as headless/preview/
        // export — rendering adds presentation only, never gameplay.
        add_gameplay_plugins(&mut app, true);
        // TASK-198: tick-driven production animation advance (rect
        // swaps only; zero-delta capture updates are no-ops).
        app.add_systems(Update, advance_production_animations);
        // Capture observers + mirror resource, registered before
        // finish() like any other app wiring.
        app.world_mut().init_resource::<LatestFrame>();
        let pending_path: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
        {
            let pending = pending_path.clone();
            app.add_observer(move |on: On<ScreenshotCaptured>| {
                if let Ok(mut slot) = pending.lock() {
                    if let Some(path) = slot.take() {
                        save_to_disk(path)(on);
                    }
                }
            });
        }
        app.add_observer(
            |on: On<ScreenshotCaptured>, mut latest: ResMut<LatestFrame>| {
                let image = &on.image;
                latest.sequence += 1;
                latest.width = image.width();
                latest.height = image.height();
                latest.rgba = image.data.clone().unwrap_or_default();
            },
        );
        // TASK-198: caller wiring (export plugins/spawners/loaders)
        // registered while the app can still accept plugins/systems.
        configure(&mut app);
        // Manual-update apps must run the same build finalization
        // `App::run()` performs: `RenderPlugin::finish` unpacks the
        // (already created) wgpu resources into the render world
        // and flips `RenderState` to ready. Without it the render
        // schedule runs against an uninitialized render world.
        app.finish();
        app.cleanup();
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(Duration::ZERO);
        // Warm-up on the still-empty world (zero effective delta),
        // mirroring HeadlessRunner::with_options.
        app.update();
        spawn_all_assets(app.world_mut(), assets_by_path);
        Self::apply_production_presentation(
            app.world_mut(),
            assets_by_path,
            texture_root.as_deref(),
        );

        // Render-target image via the canonical constructor:
        // both-world asset usage plus TEXTURE_BINDING | COPY_DST |
        // RENDER_ATTACHMENT texture usages. (Hand-rolled
        // `new_fill` defaults lack RENDER_ATTACHMENT and wgpu
        // rejects the camera pass: "texture view is not
        // renderable".)
        let mut image = Image::new_target_texture(
            options.width,
            options.height,
            TextureFormat::Rgba8UnormSrgb,
            None,
        );
        image.data = Some(vec![0, 0, 0, 255].repeat((options.width * options.height) as usize));
        image.texture_descriptor.label = Some("task179_offscreen_target".into());
        let target = app.world_mut().resource_mut::<Assets<Image>>().add(image);

        let camera = app
            .world_mut()
            .spawn((
                Camera2d,
                RenderTarget::Image(ImageRenderTarget {
                    handle: target.clone(),
                    scale_factor: 1.0,
                }),
                Camera {
                    clear_color: ClearColorConfig::Custom(options.clear_color),
                    ..default()
                },
                Transform::default(),
            ))
            .id();

        Self {
            app,
            tick_dt,
            width: options.width,
            height: options.height,
            target,
            camera,
            tick_count: 0,
            pending_path,
        }
    }

    /// Production presentation (TASK-198, supersedes the TASK-179
    /// preview-quad sizing): mirror the preview's empty-asset
    /// 100×100 quad onto sprites with no resolved texture, assign
    /// decoded PNG textures for non-empty `editor.Sprite2D.asset`
    /// paths under `texture_root`, and bind auto-play animation
    /// clips (frame-0 poster + [`ProductionAnimation`]). Sprites
    /// spawned by a `with_configurer` spawner have no JSON info
    /// here and keep the quad fallback when size-less. Runs no
    /// simulation tick.
    fn apply_production_presentation(
        world: &mut World,
        assets_by_path: &BTreeMap<String, SceneAssetDocument>,
        texture_root: Option<&Path>,
    ) {
        // Scene-level clip definitions from every asset document.
        // `SceneAssetDocument.extension_data` is a flattened bag:
        // clips authored at document top level land there directly,
        // while files carrying a nested `"extension_data": {...}`
        // object (the sample files' shape) nest one level deeper —
        // accept both spellings.
        let mut clips: Vec<AnimationClip> = Vec::new();
        for doc in assets_by_path.values() {
            let raw = doc
                .extension_data
                .get(editor_model::animation_clip::ANIMATION_CLIPS_KEY)
                .or_else(|| {
                    doc.extension_data.get("extension_data").and_then(|nested| {
                        nested.get(editor_model::animation_clip::ANIMATION_CLIPS_KEY)
                    })
                });
            if let Some(raw) = raw {
                if let Ok(mut parsed) = serde_json::from_value::<Vec<AnimationClip>>(raw.clone()) {
                    clips.append(&mut parsed);
                }
            }
        }
        // Per-entity Sprite2D info, keyed by the loader-spawned
        // entity `Name` (flat spawn: Name component == entity name).
        struct SpriteInfo {
            asset: String,
            clip: Option<(String, bool)>,
        }
        let mut infos: BTreeMap<String, SpriteInfo> = BTreeMap::new();
        for doc in assets_by_path.values() {
            for entity in &doc.entities {
                for comp in &entity.components {
                    if comp.type_id != "editor.Sprite2D" {
                        continue;
                    }
                    let asset = comp
                        .values
                        .get("asset")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let clip = comp
                        .values
                        .get("clip")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(|name| {
                            (
                                name.to_string(),
                                comp.values
                                    .get("clip_auto_play")
                                    .and_then(serde_json::Value::as_bool)
                                    .unwrap_or(true),
                            )
                        });
                    infos.insert(entity.name.clone(), SpriteInfo { asset, clip });
                }
            }
        }
        // Pre-decode every texture this presentation may assign:
        // sprite assets and bound-clip atlases (atlas falls back
        // to the sprite's own asset when the clip declares none).
        let mut needed: Vec<String> = Vec::new();
        for info in infos.values() {
            if !info.asset.is_empty() {
                needed.push(info.asset.clone());
            }
            if let Some((clip_name, true)) = &info.clip {
                if let Some(clip) = clips.iter().find(|c| &c.name == clip_name) {
                    let atlas = if clip.atlas.is_empty() {
                        info.asset.clone()
                    } else {
                        clip.atlas.clone()
                    };
                    if !atlas.is_empty() {
                        needed.push(atlas);
                    }
                }
            }
        }
        let mut decoded: HashMap<String, Image> = HashMap::new();
        for rel in needed {
            if !decoded.contains_key(&rel) {
                if let Some(image) = decode_texture_png(texture_root, &rel) {
                    decoded.insert(rel, image);
                }
            }
        }

        world
            .run_system_once(
                move |mut commands: Commands,
                      mut images: ResMut<Assets<Image>>,
                      mut query: Query<(Entity, &Name, &mut Sprite)>| {
                    let mut handles: HashMap<String, Handle<Image>> = HashMap::new();
                    for (entity, name, mut sprite) in &mut query {
                        let info = infos.get(name.as_str());
                        let mut animation: Option<ProductionAnimation> = None;
                        if let Some(info) = info {
                            if let Some((clip_name, true)) = &info.clip {
                                if let Some(clip) = clips.iter().find(|c| &c.name == clip_name) {
                                    if let Some(frame) = clip.frames.first() {
                                        let atlas = if clip.atlas.is_empty() {
                                            info.asset.clone()
                                        } else {
                                            clip.atlas.clone()
                                        };
                                        if let Some(handle) = texture_handle(
                                            &atlas,
                                            &mut decoded,
                                            &mut handles,
                                            &mut images,
                                        ) {
                                            sprite.image = handle;
                                            sprite.custom_size = None;
                                            sprite.rect = Some(atlas_rect_to_sprite_rect(*frame));
                                            animation = Some(ProductionAnimation {
                                                clip_name: clip.name.clone(),
                                                frames: clip.frames.clone(),
                                                frame_duration_ms: clip.frame_duration_ms,
                                                loop_: clip.loop_,
                                                elapsed_ms: 0.0,
                                                frame_index: 0,
                                            });
                                        }
                                    }
                                }
                            }
                            if animation.is_none() {
                                let resolved = !info.asset.is_empty()
                                    && texture_handle(
                                        &info.asset,
                                        &mut decoded,
                                        &mut handles,
                                        &mut images,
                                    )
                                    .is_some();
                                if resolved {
                                    sprite.image = handles[&info.asset].clone();
                                    sprite.custom_size = None;
                                    sprite.rect = None;
                                } else if sprite.custom_size.is_none() {
                                    sprite.custom_size = Some(Vec2::splat(SPRITE_QUAD_SIZE));
                                }
                            }
                        } else if sprite.custom_size.is_none() {
                            // Spawner-produced sprite (no JSON info):
                            // the TASK-179 preview quad fallback.
                            sprite.custom_size = Some(Vec2::splat(SPRITE_QUAD_SIZE));
                        }
                        if let Some(animation) = animation {
                            commands.entity(entity).insert(animation);
                        }
                    }
                },
            )
            .expect("offscreen: production presentation system must run");
    }

    /// Advance exactly one simulation tick with `input` — identical
    /// input/clock handling to `HeadlessRunner::tick`. Rendering
    /// happens inside this same update (Bevy renders every update),
    /// but no screenshot is taken implicitly.
    pub fn tick(&mut self, input: TickInput) {
        {
            let mut keys = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            for (key, held) in [
                (KeyCode::ArrowLeft, input.left),
                (KeyCode::ArrowRight, input.right),
                (KeyCode::Space, input.jump),
            ] {
                if held {
                    keys.press(key);
                } else {
                    keys.release(key);
                }
            }
        }
        *self.app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(self.tick_dt);
        self.app.update();
        self.tick_count += 1;
    }

    /// Advance one tick per entry of `inputs`, in order.
    pub fn run(&mut self, inputs: &[TickInput]) {
        for input in inputs {
            self.tick(*input);
        }
    }

    /// Ticks executed so far.
    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }

    /// Capture the current simulation state (after the ticks
    /// already applied) as a PNG at `path`, full frame.
    ///
    /// Runs only zero-duration render updates while waiting, so
    /// capturing never advances gameplay. Returns an error if no
    /// frame arrives within [`MAX_CAPTURE_FRAMES`] updates (no
    /// usable wgpu backend — see module "Limits") or if every
    /// captured frame is a single clear color (renderer up but
    /// sprite pipeline never ready).
    pub fn capture(&mut self, path: impl AsRef<Path>) -> Result<CaptureReport, String> {
        self.capture_inner(path.as_ref(), None)
    }

    /// Like [`Self::capture`] but through a camera viewport
    /// restricted to `region`. Bevy viewport semantics: the
    /// camera renders the scene INTO that sub-rectangle of the
    /// target (a sub-camera view, scaled to the rect — not a crop
    /// of the full-frame image), and pixels outside it RETAIN the
    /// previous frame's contents (the target is not cleared
    /// wholesale). The viewport is restored afterwards, so the
    /// next full-frame capture is unaffected.
    pub fn capture_region(
        &mut self,
        path: impl AsRef<Path>,
        region: PixelRegion,
    ) -> Result<CaptureReport, String> {
        assert!(
            region.width > 0 && region.height > 0,
            "region must be non-empty: {region:?}"
        );
        assert!(
            region.x.saturating_add(region.width) <= self.width
                && region.y.saturating_add(region.height) <= self.height,
            "region {region:?} exceeds target {}x{}",
            self.width,
            self.height
        );
        self.capture_inner(path.as_ref(), Some(region))
    }

    fn set_viewport(&mut self, region: Option<PixelRegion>) {
        let world = self.app.world_mut();
        let mut camera = world.get_mut::<Camera>(self.camera).expect("camera entity");
        camera.viewport = region.map(|r| Viewport {
            physical_position: UVec2::new(r.x, r.y),
            physical_size: UVec2::new(r.width, r.height),
            ..default()
        });
    }

    /// One zero-duration render update (no gameplay advance).
    fn render_update(&mut self) {
        *self.app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(Duration::ZERO);
        self.app.update();
    }

    fn latest_sequence(&self) -> u64 {
        self.app.world().resource::<LatestFrame>().sequence
    }

    /// Distinct RGBA colors in the latest mirrored frame (sampled
    /// exhaustively; frames here are <= 480x320 by construction).
    /// `<= 1` means "clear color only" (pipeline not ready).
    fn latest_distinct_colors(&self) -> usize {
        let latest = self.app.world().resource::<LatestFrame>();
        let mut seen = std::collections::BTreeSet::new();
        for px in latest.rgba.chunks_exact(4) {
            seen.insert([px[0], px[1], px[2], px[3]]);
        }
        seen.len()
    }

    fn capture_inner(
        &mut self,
        path: &Path,
        region: Option<PixelRegion>,
    ) -> Result<CaptureReport, String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("create capture dir {}: {e}", parent.display()))?;
            }
        }
        // A previous capture's file must not satisfy this wait.
        let _ = std::fs::remove_file(path);
        self.set_viewport(region);
        let result = self.capture_attempts(path);
        self.set_viewport(None);
        result
    }

    fn capture_attempts(&mut self, path: &Path) -> Result<CaptureReport, String> {
        let mut frames_waited: u64 = 0;
        for _attempt in 0..MAX_CAPTURE_ATTEMPTS {
            *self.pending_path.lock().expect("pending path mutex") = Some(path.to_path_buf());
            let before = self.latest_sequence();
            self.app
                .world_mut()
                .spawn(Screenshot::image(self.target.clone()));
            let mut seen_new_frame = false;
            while frames_waited < MAX_CAPTURE_FRAMES {
                self.render_update();
                frames_waited += 1;
                if self.latest_sequence() > before {
                    seen_new_frame = true;
                    break;
                }
            }
            if !seen_new_frame {
                *self.pending_path.lock().expect("pending path mutex") = None;
                return Err(format!(
                    "offscreen capture timed out after {MAX_CAPTURE_FRAMES} render-only \
                     frames: no screenshot frame arrived (no usable wgpu backend? see \
                     device-creation log lines above)"
                ));
            }
            // save_to_disk writes from an async task; the mirrored
            // frame above proves the capture fired, give the writer
            // bounded render updates to land the file.
            let mut waited_for_file = 0u64;
            while !path.exists() && waited_for_file < MAX_CAPTURE_FRAMES {
                self.render_update();
                frames_waited += 1;
                waited_for_file += 1;
            }
            if !path.exists() {
                return Err(format!(
                    "offscreen capture: screenshot fired but PNG never appeared at {} \
                     after {waited_for_file} frames",
                    path.display()
                ));
            }
            if self.latest_distinct_colors() > 1 {
                return Ok(CaptureReport {
                    path: path.to_path_buf(),
                    width: self.width,
                    height: self.height,
                    frames_waited,
                });
            }
            // Clear-color-only frame: pipelines still compiling.
            // Delete and retry with a fresh screenshot.
            let _ = std::fs::remove_file(path);
        }
        Err(format!(
            "offscreen capture: {MAX_CAPTURE_ATTEMPTS} screenshots over {frames_waited} \
             frames were all a single clear color (sprite pipeline never became ready)"
        ))
    }

    /// Escape hatch for probes/assertions on the live world.
    pub fn world(&self) -> &World {
        self.app.world()
    }

    /// Escape hatch for probes/assertions on the live world.
    pub fn world_mut(&mut self) -> &mut World {
        self.app.world_mut()
    }
}

/// Decode a PNG under `texture_root` into a Bevy `Image` asset
/// value (TASK-198). PNG only (the `image` crate's png feature);
/// any failure returns `None` and the caller keeps the declared
/// color-quad fallback — never a fabricated texture.
fn decode_texture_png(texture_root: Option<&Path>, asset: &str) -> Option<Image> {
    let root = texture_root?;
    let path = root.join(asset);
    let decoded = image::open(&path).ok()?;
    let rgba = decoded.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    let mut image = Image::default();
    image.data = Some(rgba.into_raw());
    image.texture_descriptor.size = bevy::render::render_resource::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    image.texture_descriptor.format = TextureFormat::Rgba8UnormSrgb;
    // Nearest sampling: atlas frames stay crisp and never bleed
    // texels across frame borders (the preview's default profile
    // behavior for unprofiled assets is likewise unfiltered).
    image.sampler = bevy::image::ImageSampler::nearest();
    Some(image)
}

/// Move a pre-decoded texture into `Assets<Image>` once and hand
/// out its handle thereafter (presentation helper, TASK-198).
fn texture_handle(
    path: &str,
    decoded: &mut HashMap<String, Image>,
    handles: &mut HashMap<String, Handle<Image>>,
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    if let Some(handle) = handles.get(path) {
        return Some(handle.clone());
    }
    let image = decoded.remove(path)?;
    let handle = images.add(image);
    handles.insert(path.to_string(), handle.clone());
    Some(handle)
}
