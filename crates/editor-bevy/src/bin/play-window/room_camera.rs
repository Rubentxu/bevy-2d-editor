//! Frame small, complete textured rooms in both the editor and its player.
//! Do not resize the view as actors move or pickups disappear.
use super::{PlayerController, PrimaryWindow};
use bevy::prelude::*;
use bevy::sprite::Anchor;
use editor_bevy::PlayMode;
use editor_bevy::visual_interpolation::VisualInterpolationState;
use std::path::{Path, PathBuf};

#[derive(Resource)]
pub(super) struct RoomBounds(Rect);

/// Manual editorial view (TASK-818, UI-C09/C10/C11): the auto-fit
/// framing above stays the default, but once the user zooms or
/// pans in Edit the chosen center/scale wins until Fit restores
/// the framing. `zoom` is relative to the fit scale and clamped
/// to the reference range 0.25..=8 (UI-C10). The state is a plain
/// resource so Studio dispatch owns the gestures while this
/// module owns the projection math.
#[derive(Resource, Clone, Debug)]
pub(super) struct EditorViewState {
    pub(super) pan: Vec2,
    pub(super) zoom: f32,
    pub(super) manual: bool,
    pub(super) grid: bool,
}

impl Default for EditorViewState {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
            manual: false,
            grid: false,
        }
    }
}

/// Side-panel widths of the Studio layout (`studio_ui::setup`:
/// Hierarchy on the left, Inspector on the right, both fixed
/// with `flex_shrink: 0`). One shared source for the layout
/// and for `fit` below, so the widths `fit` discounts in Edit
/// can never drift from the panels actually on screen
/// (UI-S01, TASK-818 R07).
pub(super) const HIERARCHY_PANEL_WIDTH: f32 = 204.0;
pub(super) const INSPECTOR_PANEL_WIDTH: f32 = 264.0;

impl EditorViewState {
    pub(super) fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(0.25, 8.0);
        self.manual = true;
    }

    pub(super) fn pan_by(&mut self, delta: Vec2) {
        self.pan += delta;
        self.manual = true;
    }

    /// Zoom by `factor` keeping the world point at
    /// `anchor_offset` (cursor world position minus the camera
    /// centre) under the cursor (UI-C10 wheel zoom): the centre
    /// moves toward that point by `offset * (1 - old/new)`, so
    /// a zoom-in at the cursor keeps the cursor anchored.
    /// `anchor_offset = Vec2::ZERO` is a centred zoom. The
    /// relative range clamps to 0.25..=8 exactly like
    /// `zoom_by`; at a limit the pan is left untouched.
    pub(super) fn zoom_at(&mut self, factor: f32, anchor_offset: Vec2) {
        let old = self.zoom.clamp(0.25, 8.0);
        let new = (old * factor).clamp(0.25, 8.0);
        self.manual = true;
        self.zoom = new;
        if new != old {
            self.pan += anchor_offset * (1.0 - old / new);
        }
    }

    /// Restore the auto-fit framing (UI-C10 "Ajustar · F"); the
    /// grid toggle is a display preference and survives a refit.
    pub(super) fn fit_again(&mut self) {
        let grid = self.grid;
        *self = Self {
            grid,
            ..Default::default()
        };
    }
}

/// Editorial camera center/scale for one frame: the fit result
/// when the user has not taken manual control, otherwise the fit
/// center displaced by `pan` at `fit_scale / zoom` (a smaller
/// orthographic scale zooms in). Pure so the clamp and offset
/// contract is testable without a window.
pub(super) fn editor_transform(
    fit: Option<(Vec2, f32)>,
    fallback: Vec2,
    view: &EditorViewState,
) -> (Vec2, f32) {
    if !view.manual {
        return fit.unwrap_or((fallback, 1.0));
    }
    let (center, scale) = fit.unwrap_or((fallback, 1.0));
    (
        center + view.pan,
        (scale / view.zoom.clamp(0.25, 8.0)).max(0.01),
    )
}

/// World pan delta for one frame of a screen-space hand drag
/// (UI-C09 middle-button pan): the drawing follows the cursor,
/// so the camera centre moves opposite the screen delta —
/// `-dx * scale` in x, `+dy * scale` in y (window pixels grow
/// downward, world Y grows upward) — with `scale` the current
/// orthographic scale (world units per pixel). Pure so the
/// grab semantics are testable without a window.
pub(super) fn screen_drag_pan_delta(last_px: Vec2, now_px: Vec2, scale: f32) -> Vec2 {
    Vec2::new(
        -(now_px.x - last_px.x) * scale,
        (now_px.y - last_px.y) * scale,
    )
}

/// Project sidecar holding each scene's manual editorial view
/// (UI-C08 across restarts): `<project>/.bevy-studio-view.json`,
/// never the scene JSON itself, so saving a document stays
/// byte-identical whether or not a view was persisted. A
/// missing or corrupt sidecar simply means "auto-fit".
pub(super) const VIEW_SIDECAR_NAME: &str = ".bevy-studio-view.json";

pub(super) fn view_sidecar_path(project_dir: &Path) -> PathBuf {
    project_dir.join(VIEW_SIDECAR_NAME)
}

/// Sidecar key for one scene: its path relative to the project
/// root when it lives inside the project (so the project stays
/// movable), else its file name.
pub(super) fn view_scene_key(project_dir: &Path, scene_path: &Path) -> String {
    scene_path
        .strip_prefix(project_dir)
        .unwrap_or(scene_path)
        .to_string_lossy()
        .into_owned()
}

/// The persisted manual view for `scene_path`, when the
/// sidecar holds a readable entry for it.
pub(super) fn load_persisted_view(
    project_dir: &Path,
    scene_path: &Path,
) -> Option<EditorViewState> {
    let text = std::fs::read_to_string(view_sidecar_path(project_dir)).ok()?;
    let root: serde_json::Value = serde_json::from_str(&text).ok()?;
    let entry = root
        .get("views")?
        .get(view_scene_key(project_dir, scene_path))?;
    let pan = entry.get("pan")?.as_array()?;
    let x = pan.first()?.as_f64()? as f32;
    let y = pan.get(1)?.as_f64()? as f32;
    Some(EditorViewState {
        pan: Vec2::new(x, y),
        zoom: entry
            .get("zoom")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(1.0)
            .clamp(0.25, 8.0) as f32,
        manual: entry
            .get("manual")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        grid: entry
            .get("grid")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    })
}

/// Persist `view` for `scene_path` in the project sidecar,
/// preserving every other scene's entry. Read-modify-write;
/// a corrupt existing file is replaced by a fresh one rather
/// than failing the edit session.
pub(super) fn store_persisted_view(
    project_dir: &Path,
    scene_path: &Path,
    view: &EditorViewState,
) -> std::io::Result<()> {
    let path = view_sidecar_path(project_dir);
    let mut root: serde_json::Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| serde_json::json!({ "version": 1, "views": {} }));
    if root.get("views").is_none() {
        root["views"] = serde_json::json!({});
    }
    root["views"][view_scene_key(project_dir, scene_path)] = serde_json::json!({
        "pan": [view.pan.x, view.pan.y],
        "zoom": view.zoom,
        "manual": view.manual,
        "grid": view.grid,
    });
    let text = serde_json::to_string_pretty(&root)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, text)
}

/// Grid segments over `[-half, half]^2` at `step` world units,
/// for the editorial grid (UI-C11). World Y stays up: the set is
/// symmetric, so scene coordinates and the drawing coincide.
pub(super) fn grid_segments(half: f32, step: f32) -> Vec<(Vec2, Vec2)> {
    if half <= 0.0 || step <= 0.0 {
        return Vec::new();
    }
    let count = (half / step).floor() as i32;
    let mut segments = Vec::with_capacity((2 * count + 1) as usize * 2);
    for i in -count..=count {
        let c = i as f32 * step;
        segments.push((Vec2::new(c, -half), Vec2::new(c, half)));
        segments.push((Vec2::new(-half, c), Vec2::new(half, c)));
    }
    segments
}

type CameraQuery<'w, 's, 't, 'p> = Query<
    'w,
    's,
    (&'t mut Transform, Option<&'p mut Projection>),
    (With<Camera2d>, Without<PlayerController>),
>;
type PlayerQuery<'w, 's, 't> =
    Query<'w, 's, (Entity, &'t Transform), (With<PlayerController>, Without<Camera2d>)>;

pub(super) fn capture(world: &mut World, entities: &[Entity]) {
    let images = world.resource::<Assets<Image>>();
    let mut bounds = Rect::EMPTY;
    let mut textured = false;
    for &id in entities {
        let (Some(transform), Some(sprite)) = (world.get::<Transform>(id), world.get::<Sprite>(id))
        else {
            continue;
        };
        let image = images.get(&sprite.image);
        textured |= sprite.image.id() != bevy::asset::AssetId::default() && image.is_some();
        let size = sprite
            .custom_size
            .or_else(|| sprite.rect.map(|r| r.size()))
            .or_else(|| image.map(|i| i.size().as_vec2()))
            .unwrap_or(Vec2::splat(100.0));
        let anchor = world.get::<Anchor>(id).copied().unwrap_or_default().0;
        for corner in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE] {
            let local = (corner - Vec2::splat(0.5) - anchor) * size;
            bounds = bounds.union_point(transform.transform_point(local.extend(0.0)).truncate());
        }
    }
    if textured && bounds.size().min_element() > 0.0 {
        world.insert_resource(RoomBounds(bounds));
    } else {
        world.remove_resource::<RoomBounds>();
    }
}

fn fit(bounds: Rect, size: Vec2, edit: bool) -> Option<(Vec2, f32)> {
    // TASK-818 (UI-S01): in Edit the side panels are in-flow
    // and always on screen, so a room fitted to the whole
    // window slides under Hierarchy/Inspector (Stanley born
    // half-covered, the door at (270, -102) off-canvas at
    // 1280x800 and 1440x900). Discount their real widths
    // (shared constants with `studio_ui`) plus the same 24px
    // total margin Play keeps, and centre on the canvas
    // between them: its centre sits `(left - right) / 2` px
    // from the window centre, so the camera centre shifts by
    // the opposite amount at the fitted scale. Play (panels
    // hidden) keeps the whole-window framing unchanged.
    let (discount_x, canvas_dx_px) = if edit {
        (
            HIERARCHY_PANEL_WIDTH + INSPECTOR_PANEL_WIDTH + 24.0,
            (HIERARCHY_PANEL_WIDTH - INSPECTOR_PANEL_WIDTH) / 2.0,
        )
    } else {
        (24.0, 0.0)
    };
    let available = size - Vec2::new(discount_x, if edit { 176.0 } else { 24.0 });
    if available.min_element() <= 0.0 {
        return None;
    }
    let scale = (bounds.size() / available).max_element();
    let projected = scale.max(0.25);
    (scale <= 1.0).then_some((
        bounds.center() + Vec2::new(-canvas_dx_px * projected, 0.0),
        projected,
    ))
}

pub(super) fn follow_player_camera(
    visual: Option<Res<VisualInterpolationState>>,
    bounds: Option<Res<RoomBounds>>,
    mode: Option<Res<PlayMode>>,
    view: Option<Res<EditorViewState>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: CameraQuery<'_, '_, '_, '_>,
    players: PlayerQuery<'_, '_, '_>,
) {
    let edit = mode.is_some_and(|m| *m == PlayMode::Edit);
    let framed = bounds.and_then(|b| fit(b.0, windows.single().ok()?.size(), edit));
    // TASK-818 (UI-C09/C10): a manual editorial view (zoom/pan)
    // overrides the auto-fit in Edit only; Play keeps framing
    // the room exactly as before.
    if edit
        && let Some(view) = &view
        && view.manual
    {
        let (center, scale) = editor_transform(framed, Vec2::ZERO, view);
        for (mut transform, mut projection) in &mut cameras {
            transform.translation = center.extend(0.0);
            if let Some(Projection::Orthographic(p)) = projection.as_deref_mut()
                && p.scale != scale
            {
                p.scale = scale;
            }
        }
        return;
    }
    let fallback = if edit {
        Vec2::ZERO
    } else if let Ok((entity, player)) = players.single() {
        visual
            .and_then(|v| v.visual_position(entity))
            .unwrap_or(player.translation)
            .truncate()
    } else {
        Vec2::ZERO
    };
    let (center, scale) = framed.unwrap_or((fallback, 1.0));
    for (mut transform, mut projection) in &mut cameras {
        transform.translation = center.extend(0.0);
        if let Some(Projection::Orthographic(p)) = projection.as_deref_mut()
            && p.scale != scale
        {
            p.scale = scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_rooms_are_centered_and_large_maps_still_scroll() {
        let center = Vec2::new(37.0, -20.0);
        let room = Rect::from_center_size(center, Vec2::new(640.0, 384.0));
        let screen = Vec2::new(960.0, 640.0);
        // Play keeps the whole-window framing: centred on the
        // room, no panel discount (the panels are hidden).
        let (target, scale) = fit(room, screen, false).unwrap();
        assert_eq!(target, center);
        assert!(scale < 1.0);
        assert!(room.height() / scale <= 616.01);
        let wide = Rect::from_center_size(center, Vec2::new(4096.0, 800.0));
        assert!(fit(wide, screen, false).is_none());
    }

    #[test]
    fn edit_fit_discounts_side_panels_and_centers_on_canvas() {
        // UI-S01 at the two working resolutions: the muelle
        // room is 640x384 centred on the origin; the door
        // (goal) sits at (270, -102) with half-width 28 and
        // Stanley (player) at (-270, -116) with half-width 32.
        // Both must land fully inside the canvas between the
        // Hierarchy (left) and Inspector (right) panels.
        let room = Rect::from_center_size(Vec2::ZERO, Vec2::new(640.0, 384.0));
        for (w, h) in [(1280.0, 800.0), (1440.0, 900.0)] {
            let (center, scale) = fit(room, Vec2::new(w, h), true).unwrap();
            let panels = HIERARCHY_PANEL_WIDTH + INSPECTOR_PANEL_WIDTH;
            let expected = (640.0 / (w - panels - 24.0)).max(384.0 / (h - 176.0));
            assert!(
                (scale - expected).abs() < 1e-4,
                "{w}x{h}: scale {scale} != panel-discounted {expected}"
            );
            // World x -> screen px under this camera.
            let px = |world_x: f32| w / 2.0 + (world_x - center.x) / scale;
            let canvas_left = HIERARCHY_PANEL_WIDTH;
            let canvas_right = w - INSPECTOR_PANEL_WIDTH;
            // The room centre lands on the canvas centre.
            assert!(
                (px(0.0) - (canvas_left + canvas_right) / 2.0).abs() < 1e-3,
                "{w}x{h}: room centre off canvas centre"
            );
            // Door fully visible between the panels.
            assert!(
                px(270.0) - 28.0 / scale >= canvas_left,
                "{w}x{h}: door left under Hierarchy"
            );
            assert!(
                px(270.0) + 28.0 / scale <= canvas_right,
                "{w}x{h}: door right under Inspector"
            );
            // Stanley born complete, clear of Hierarchy.
            assert!(
                px(-270.0) - 32.0 / scale >= canvas_left,
                "{w}x{h}: Stanley under Hierarchy"
            );
            assert!(
                px(-270.0) + 32.0 / scale <= canvas_right,
                "{w}x{h}: Stanley under Inspector"
            );
            // And the whole fitted room fits the canvas width.
            assert!(px(-320.0) >= canvas_left && px(320.0) <= canvas_right);
        }
        // Below the working size a 640-wide room no longer
        // fits the canvas at unit scale: no fit (manual
        // pan/zoom from the origin), never a fit that hides
        // the room under the panels.
        assert!(fit(room, Vec2::new(960.0, 640.0), true).is_none());
    }

    #[test]
    fn manual_editor_view_pans_zooms_clamps_and_refits() {
        let fit = Some((Vec2::new(10.0, 20.0), 0.5));
        let mut view = EditorViewState::default();
        // Auto-fit until the user takes manual control.
        assert_eq!(
            editor_transform(fit, Vec2::ZERO, &view),
            (Vec2::new(10.0, 20.0), 0.5)
        );
        view.zoom_by(2.0);
        view.pan_by(Vec2::new(5.0, -3.0));
        assert_eq!(
            editor_transform(fit, Vec2::ZERO, &view),
            (Vec2::new(15.0, 17.0), 0.25)
        );
        // Relative zoom saturates at the UI-C10 reference range.
        for _ in 0..10 {
            view.zoom_by(2.0);
        }
        assert_eq!(view.zoom, 8.0);
        for _ in 0..20 {
            view.zoom_by(0.5);
        }
        assert_eq!(view.zoom, 0.25);
        // No fitted room: manual control starts from the origin
        // at unit scale (empty-room editing stays possible).
        assert_eq!(editor_transform(None, Vec2::ZERO, &view), (view.pan, 4.0));
        view.grid = true;
        view.fit_again();
        assert!(!view.manual && view.grid && view.zoom == 1.0 && view.pan == Vec2::ZERO);
    }

    #[test]
    fn grid_segments_cover_the_room_symmetrically() {
        let segments = grid_segments(128.0, 64.0);
        // Coordinates -128,-64,0,64,128 in both directions.
        assert_eq!(segments.len(), 10);
        assert!(segments.contains(&(Vec2::new(0.0, -128.0), Vec2::new(0.0, 128.0))));
        assert!(segments.contains(&(Vec2::new(-128.0, 0.0), Vec2::new(128.0, 0.0))));
        assert!(grid_segments(0.0, 64.0).is_empty());
        assert!(grid_segments(128.0, 0.0).is_empty());
    }

    #[test]
    fn zoom_at_anchors_on_the_cursor_point_and_clamps() {
        let mut view = EditorViewState::default();
        // Zoom in x2 at a cursor 100 right / 40 down (world -40
        // in Y) from the centre: the centre moves halfway
        // toward that point, pinning it under the cursor.
        view.zoom_at(2.0, Vec2::new(100.0, -40.0));
        assert!(view.manual);
        assert_eq!(view.zoom, 2.0);
        assert_eq!(view.pan, Vec2::new(50.0, -20.0));
        // Zooming back out at the same screen cursor (now only
        // 50/-20 from the moved centre) restores the framing.
        view.zoom_at(0.5, Vec2::new(50.0, -20.0));
        assert_eq!(view.zoom, 1.0);
        assert_eq!(view.pan, Vec2::ZERO);
        // Centred zoom leaves the pan alone.
        view.zoom_at(2.0, Vec2::ZERO);
        assert_eq!(view.pan, Vec2::ZERO);
        // At the UI-C10 ceiling a further zoom-in changes
        // nothing — no pan drift at the limit.
        view.zoom = 8.0;
        view.zoom_at(2.0, Vec2::new(100.0, 0.0));
        assert_eq!(view.zoom, 8.0);
        assert_eq!(view.pan, Vec2::ZERO);
    }

    #[test]
    fn screen_drag_delta_grabs_the_world() {
        // Cursor moves right 30px and up 20px (window Y down)
        // at 0.5 world units per pixel: the drawing follows
        // the cursor, so the centre moves left 15 and down 10
        // in world coordinates.
        assert_eq!(
            screen_drag_pan_delta(Vec2::new(100.0, 100.0), Vec2::new(130.0, 80.0), 0.5),
            Vec2::new(-15.0, -10.0)
        );
        assert_eq!(
            screen_drag_pan_delta(Vec2::new(100.0, 100.0), Vec2::new(100.0, 100.0), 2.0),
            Vec2::ZERO
        );
    }

    #[test]
    fn view_sidecar_round_trips_per_scene_without_touching_the_scene() {
        let root = std::env::temp_dir().join(format!(
            "bevy-view-sidecar-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let scenes = root.join("scenes");
        std::fs::create_dir_all(&scenes).unwrap();
        let muelle = scenes.join("muelle.scene.json");
        let plaza = scenes.join("plaza.scene.json");
        std::fs::write(&muelle, "{}").unwrap();
        std::fs::write(&plaza, "[]").unwrap();
        // No sidecar yet: auto-fit wins.
        assert!(load_persisted_view(&root, &muelle).is_none());
        let view = EditorViewState {
            pan: Vec2::new(10.0, -5.0),
            zoom: 2.5,
            manual: true,
            grid: true,
        };
        store_persisted_view(&root, &muelle, &view).unwrap();
        let loaded = load_persisted_view(&root, &muelle).expect("entry must round-trip");
        assert_eq!(loaded.pan, view.pan);
        assert_eq!(loaded.zoom, view.zoom);
        assert_eq!(loaded.manual, view.manual);
        assert_eq!(loaded.grid, view.grid);
        // Keys are project-relative, so the project stays movable.
        assert_eq!(view_scene_key(&root, &muelle), "scenes/muelle.scene.json");
        // A second scene stores independently and does not
        // disturb the first entry.
        store_persisted_view(
            &root,
            &plaza,
            &EditorViewState {
                pan: Vec2::new(-1.0, 2.0),
                zoom: 0.5,
                manual: true,
                grid: false,
            },
        )
        .unwrap();
        assert_eq!(load_persisted_view(&root, &muelle).unwrap().zoom, 2.5);
        assert_eq!(load_persisted_view(&root, &plaza).unwrap().zoom, 0.5);
        // The scene JSONs themselves are untouched.
        assert_eq!(std::fs::read_to_string(&muelle).unwrap(), "{}");
        assert_eq!(std::fs::read_to_string(&plaza).unwrap(), "[]");
        // A corrupt sidecar degrades to auto-fit, never a panic.
        std::fs::write(view_sidecar_path(&root), "not json").unwrap();
        assert!(load_persisted_view(&root, &muelle).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod native_sprite_tests {
    use super::super::{
        SceneStableId, presentation_fixup, scene_asset_from_editor_scene_json, spawn_window_scene,
    };
    use super::*;
    use base64::Engine;
    use editor_application::adapters::filesystem::FilesystemProjectStore;
    use editor_bevy::preview_runtime::SpriteImageCache;
    use serde_json::json;
    use std::{fs, sync::Arc};

    #[test]
    fn png_and_atlas_survive_reentry_and_duplicate_names_without_affecting_fallback() {
        let path = std::env::temp_dir().join(format!(
            "bevy-native-sprite-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(path.join("resources")).unwrap();
        let png = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAYAAAB/qH1jAAAAFUlEQVR4nGP4z8DwHxkzQMB/GIMBAN5DCfe54cERAAAAAElFTkSuQmCC").unwrap();
        fs::write(path.join("resources/tile.png"), png).unwrap();
        editor_model::ports::register_project_store(Arc::new(
            FilesystemProjectStore::new(&path).unwrap(),
        ));
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();
        let actor = |id: &str, asset: &str| {
            json!({
                "id":id,"name":"Twin","components":[
                    {"type_id":"editor.Transform2D","values":{"scale":{"x":2.0,"y":3.0}}},
                    {"type_id":"editor.Sprite2D","values":{"color":{"r":0.5,"g":0.75,"b":1.0,"a":1.0},"asset":asset}}
                ]
            })
        };
        let mut scene = json!({
            "scene_id":"room",
            "entities":[actor("frame","tile.png"),actor("image","tile.png"),actor("color","")],
            "animation_clips":[{"name":"idle","atlas":"tile.png","frames":[{"x":0,"y":0,"w":2,"h":2}],"frame_duration_ms":50,"loop":true}]
        });
        scene["entities"][0]["components"][1]["values"]["clip"] = json!("idle");
        let doc = scene_asset_from_editor_scene_json(&scene, "scenes/room.scene.json");
        for _ in 0..2 {
            spawn_window_scene(&mut world, &doc);
            presentation_fixup(&mut world, Some(&doc));
            let ids = world
                .query::<(Entity, &SceneStableId)>()
                .iter(&world)
                .map(|(id, k)| (k.0.clone(), id))
                .collect::<std::collections::BTreeMap<_, _>>();
            let frame = world.get::<Sprite>(ids["frame"]).unwrap();
            let image = world.get::<Sprite>(ids["image"]).unwrap();
            let color = world.get::<Sprite>(ids["color"]).unwrap();
            assert_eq!(frame.image.id(), image.image.id());
            assert_eq!(frame.rect.unwrap().size(), Vec2::splat(2.0));
            assert_eq!(
                world
                    .resource::<Assets<Image>>()
                    .get(&image.image)
                    .unwrap()
                    .size(),
                UVec2::new(4, 2)
            );
            assert_eq!(image.custom_size, None);
            assert_eq!(image.color, Color::srgba(0.5, 0.75, 1.0, 1.0));
            assert_eq!(
                world.get::<Transform>(ids["image"]).unwrap().scale,
                Vec3::new(2., 3., 1.)
            );
            assert_eq!(color.custom_size, Some(Vec2::new(200., 300.)));
            assert_eq!(world.resource::<SpriteImageCache>().resolved_count(), 1);
            let z = |key: &str| world.get::<Transform>(ids[key]).unwrap().translation.z;
            assert!(z("frame") > z("image") && z("image") > z("color"));
            for id in ids.into_values() {
                world.despawn(id);
            }
        }
        fs::remove_dir_all(path).unwrap();
    }
}
