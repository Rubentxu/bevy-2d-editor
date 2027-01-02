use super::*;
use bevy::ecs::system::SystemParam;

// TASK-820 (E2-01 R07): the Sprite y Atlas space lives in its
// own module; this file only registers it (see the panel swap
// in `setup` and the bounded `input` branch below).
#[path = "studio_spaces/sprite_atlas.rs"]
pub(super) mod sprite_atlas;
// TASK-822 (E3-01 R07): the Animacion space lives in its own
// module; this file only registers it (see the panel swap in
// `setup` and the bounded `input` branch below).
#[path = "studio_spaces/animation.rs"]
pub(super) mod animation;
// TASK-824 (E4-01 R07): contenido del espacio 4 Rigging
// (panel + estado local + tests en su módulo); este fichero
// solo lo registra (decl/setup/input) sin tocar `studio.rs`.
#[path = "studio_spaces/rigging.rs"]
pub(super) mod rigging;

#[derive(Component)]
pub(super) struct Tool(pub(super) Action);
#[derive(Component)]
pub(super) struct Chrome(pub(super) bool);
/// TASK-818 (E1-02): hierarchy panel host (left), resource
/// strip host (bottom) and their per-entity row markers. Rows
/// are rebuilt by `refresh` only when the scene/entity set
/// changes — never per tick (AC5).
#[derive(Component)]
pub(super) struct TreePanel;
#[derive(Component)]
pub(super) struct ResPanel;
#[derive(Component)]
pub(super) struct TreeRow(pub(super) String);
#[derive(Component)]
pub(super) struct ResRow(pub(super) String);

/// TASK-819 (E1-03 R07): the four authoring spaces of the
/// native window. The active space is a local resource of
/// this module (`ActiveSpace`, inserted by `setup`): switching
/// spaces never touches `studio.rs` state — selection, camera
/// and draft live in the document/`Studio`/editor view and
/// survive a round-trip by construction. Spaces 2–4 are real,
/// navigable shells here; their content belongs to
/// TASK-820…825.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum StudioSpace {
    #[default]
    Scene,
    SpriteAtlas,
    Animation,
    Rigging,
}

impl StudioSpace {
    pub(super) fn from_digit(key: KeyCode) -> Option<Self> {
        match key {
            KeyCode::Digit1 => Some(Self::Scene),
            KeyCode::Digit2 => Some(Self::SpriteAtlas),
            KeyCode::Digit3 => Some(Self::Animation),
            KeyCode::Digit4 => Some(Self::Rigging),
            _ => None,
        }
    }
    pub(super) fn digit(self) -> u32 {
        match self {
            Self::Scene => 1,
            Self::SpriteAtlas => 2,
            Self::Animation => 3,
            Self::Rigging => 4,
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Scene => "Escena",
            Self::SpriteAtlas => "Sprite y Atlas",
            Self::Animation => "Animación",
            Self::Rigging => "Rigging",
        }
    }
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ActiveSpace(pub(super) StudioSpace);

/// A visible tab in the top bar. Deliberately not a `Tool`:
/// tab clicks are handled directly in `input` against this
/// marker, so the shared `Action` enum in `studio.rs` stays
/// untouched (parallel draft lane) and the Tool count the
/// B02/E1 tests assert does not move.
#[derive(Component)]
pub(super) struct SpaceTab(pub(super) StudioSpace);
/// Placeholder panel for spaces 2–4 (one per space, shown by
/// `refresh` only while its space is active).
#[derive(Component)]
pub(super) struct SpaceShell(pub(super) StudioSpace);
/// Transparent centre of the middle row: the scene canvas
/// shows through here, between the side panels.
#[derive(Component)]
pub(super) struct CanvasSpacer;
/// Right-hand inspector panel host (TASK-819 R07: replaces
/// the old bottom-bar inspector line).
#[derive(Component)]
pub(super) struct InspectorPanel;
/// TASK-815 (UI-S12 ventana): inspector «Abrir fuente desde el
/// uso» button marker. Deliberately not a `Tool`: the shared
/// `Action` enum lives in `studio.rs` (out of this lane), so
/// tint/click capture mirrors `SpaceTab` in the `input` loop.
#[derive(Component)]
pub(super) struct OpenSourceFromUseButton;
/// TASK-815 (UI-S12 ventana): «Volver a Escena» button. It
/// lives in the top bar (visible in every space), unlike the
/// inspector panel, so the return trip stays reachable from
/// inside the Sprite y Atlas space.
#[derive(Component)]
pub(super) struct BackToSceneButton;

/// TASK-815 (UI-S12 ventana): return-trip snapshot captured
/// when a source is opened from a use: stable entity id, scene
/// and `editor.Transform2D` position, so coming back recovers
/// selection and position exactly (UI-S12) instead of inferring
/// a persistent dependency from the tab switch.
#[derive(Clone, Debug)]
pub(super) struct SourceReturnSnapshot {
    scene_id: String,
    entity_id: String,
    entity_name: String,
    position: Option<(f64, f64)>,
    asset_path: String,
    space: editor_application::reimport::SourceSpace,
}

/// Pending open-source round-trip (inserted by `setup`; the
/// `input` system tolerates its absence in twins without it).
#[derive(Resource, Default)]
pub(super) struct SourceReturn {
    pending: Option<SourceReturnSnapshot>,
}

/// AC4 negative, pure half: a canvas press that lands on a
/// side/bottom panel must not select or drag the scene behind
/// it. An active drag gesture is exempt (the pointer is
/// captured by the gesture until release/cancel).
pub(super) fn canvas_blocked_by_panel(panel_hovered: bool, gesture_active: bool) -> bool {
    panel_hovered && !gesture_active
}
#[derive(Component)]
pub(super) enum Label {
    Scene,
    Inspector,
    Status,
}
const PANEL: Color = Color::srgb(0.055, 0.085, 0.14);
const BUTTON: Color = Color::srgb(0.14, 0.20, 0.29);
const TEAL: Color = Color::srgb(0.03, 0.45, 0.43);
const INK: Color = Color::srgb(0.9, 0.95, 1.);
const HINT: Color = Color::srgb(0.55, 0.85, 0.85);
fn text(s: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(s),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}
fn button(name: &str, action: Action) -> impl Bundle {
    let tint = if matches!(action, Action::Toggle) {
        TEAL
    } else {
        BUTTON
    };
    (
        Tool(action),
        Hovered::default(),
        Pickable::default(),
        Node {
            padding: UiRect::axes(px(12), px(7)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(tint),
        children![text(name, 14., INK)],
    )
}
/// One hierarchy row (UI-S02): name selects by stable id, the
/// eye toggles that same row's visibility (UI-S05).
fn tree_row(id: &str, name: &str, visible: bool) -> impl Bundle {
    (
        TreeRow(id.to_owned()),
        Node {
            padding: UiRect::axes(px(2), px(2)),
            column_gap: px(6),
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(BUTTON),
        children![
            button(name, Action::Select(id.to_owned())),
            button(
                if visible { "Eye" } else { "Off" },
                Action::ToggleVisibilityFor(id.to_owned())
            ),
        ],
    )
}

/// One scene-resource entry (UI-S04): the texture file name of
/// an entity's use. Clicking selects that use (its residue is
/// the inspector + outline); it never rewrites the texture.
fn resource_button(id: &str, label: &str) -> impl Bundle {
    (
        ResRow(id.to_owned()),
        Tool(Action::Select(id.to_owned())),
        Hovered::default(),
        Pickable::default(),
        Node {
            padding: UiRect::axes(px(8), px(4)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(BUTTON),
        children![text(label, 12., INK)],
    )
}

/// One space tab (`1 Escena`, …): a `SpaceTab` marker, not a
/// `Tool` (see `SpaceTab`). The active tab is tinted teal by
/// `input` every frame.
fn tab_button(space: StudioSpace) -> impl Bundle {
    (
        SpaceTab(space),
        Hovered::default(),
        Pickable::default(),
        Node {
            padding: UiRect::axes(px(10), px(7)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(BUTTON),
        children![(
            Text::new(format!("{} {}", space.digit(), space.label())),
            TextFont {
                font_size: FontSize::Px(14.),
                ..default()
            },
            TextColor(INK),
            Pickable::IGNORE,
        )],
    )
}

/// TASK-815 (UI-S12 ventana): inspector «Abrir fuente desde el
/// uso» button (own marker, not a `Tool` — see
/// `OpenSourceFromUseButton`). Keyboard twin: plain `O` in
/// Escena, resolved in `input` under the same guards.
fn open_source_button() -> impl Bundle {
    (
        OpenSourceFromUseButton,
        Hovered::default(),
        Pickable::default(),
        Node {
            padding: UiRect::axes(px(10), px(6)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(BUTTON),
        children![text("Abrir fuente desde el uso", 13., INK)],
    )
}

/// TASK-815 (UI-S12 ventana): top-bar «Volver a Escena» button
/// (own marker, not a `Tool`). Restores the source-return
/// snapshot when one is pending; keyboard twin: digit `1`.
fn back_to_scene_button() -> impl Bundle {
    (
        BackToSceneButton,
        Hovered::default(),
        Pickable::default(),
        Node {
            padding: UiRect::axes(px(10), px(6)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(BUTTON),
        children![text("Volver a Escena", 13., INK)],
    )
}

/// Placeholder panel of a non-Scene space: real chrome of the
/// middle row (it takes the centre when shown), with a short
/// note that its content arrives with TASK-820…825. Shown and
/// hidden by `refresh` from `ActiveSpace` only. Retained for
/// shell spaces without a module panel (TASK-824 union: the
/// four shipped spaces now register module panels, so this
/// helper is currently unused).
#[allow(dead_code)]
fn space_shell(space: StudioSpace) -> impl Bundle {
    (
        SpaceShell(space),
        Hovered::default(),
        Pickable::default(),
        Node {
            display: Display::None,
            flex_grow: 1.0,
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(16), px(16)),
            row_gap: px(8),
            ..default()
        },
        BackgroundColor(PANEL),
        children![
            text(space.label(), 20., INK),
            text(
                "Espacio reservado: su contenido llega con las tareas E2/E3/E4.",
                14.,
                HINT
            ),
            text("Pulsa 1 para volver a Escena.", 13., HINT),
        ],
    )
}
pub(super) fn setup(mut commands: Commands, fonts: Option<ResMut<Assets<bevy::text::Font>>>) {
    // TASK-817 (UI-C04 R07): replace Bevy's embedded default
    // font (FiraMono-subset, ASCII-only — ó, °, ×, ·, —, →, ±
    // all rendered as □ in the tab strip and inspector) with
    // the vendored DejaVu Sans at the same default handle, so
    // every Studio/default-font text — tabs, inspector, status
    // and project-data names like «Raíces» — shapes with real
    // glyphs. The face ships in `assets/fonts` with its
    // license and is embedded at compile time (no filesystem
    // lookup, works from any cwd). Headless twins without a
    // text plugin have no `Assets<Font>` and simply skip this.
    if let Some(mut fonts) = fonts {
        let _ = fonts.insert(
            bevy::asset::AssetId::<bevy::text::Font>::default(),
            bevy::text::Font::from_bytes(
                include_bytes!("../../../assets/fonts/DejaVuSans.ttf").to_vec(),
            ),
        );
    }
    // TASK-819 (E1-03/B02 R07): one in-flow column root owns
    // every chrome region — top bar, middle row (hierarchy |
    // canvas | inspector) and the resource strip share the
    // window by flex, so no panel can ever overlap a bar or
    // a button (the R07 pointer audit found Edit X, Prev and
    // Next covered by floating panels) and no bar wraps over
    // another region when the window is small or scaled.
    // The `Chrome`/`Tool`/`Label` entity counts are unchanged:
    // the top bar and the inspector panel replace the old
    // top/bottom bars, tabs and shells carry none of those
    // markers, and the root/middle row are pick-ignored
    // containers (the canvas shows through the middle).
    commands.insert_resource(ActiveSpace::default());
    // TASK-815 (UI-S12 ventana): pending open-source round-trip.
    commands.insert_resource(SourceReturn::default());
    // TASK-820: space-2 panel state (its module owns the rest).
    commands.insert_resource(sprite_atlas::State::default());
    // TASK-822: space-3 panel state (its module owns the rest).
    commands.insert_resource(animation::State::default());
    // TASK-824: space-4 panel state (its module owns the rest).
    commands.insert_resource(rigging::RiggingState::default());
    let row = || Node {
        width: percent(100),
        column_gap: px(8),
        row_gap: px(6),
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        ..default()
    };
    commands.spawn((
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            top: px(0),
            left: px(0),
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        children![
            // Top bar (Chrome): space tabs + primary actions on
            // row 1, secondary project/history actions on row 2.
            (
                Chrome(false),
                Hovered::default(),
                Pickable::default(),
                Node {
                    width: percent(100),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(px(12), px(8)),
                    row_gap: px(6),
                    ..default()
                },
                BackgroundColor(PANEL),
                children![
                    (
                        row(),
                        children![
                            tab_button(StudioSpace::Scene),
                            tab_button(StudioSpace::SpriteAtlas),
                            tab_button(StudioSpace::Animation),
                            tab_button(StudioSpace::Rigging),
                            button("Play   F5", Action::Toggle),
                            button("Build   F9", Action::Build),
                            button("Save", Action::Save),
                            (Label::Scene, text("", 15., INK)),
                        ],
                    ),
                    (
                        row(),
                        children![
                            button("Reload", Action::Reload),
                            button("Undo", Action::Undo),
                            button("Redo", Action::Redo),
                            button("Recent", Action::OpenMostRecent),
                            button("Recover draft", Action::RecoverDraft),
                            button("Discard draft", Action::DiscardDraft),
                            button("Help   F1", Action::ToggleHelp),
                            button("Keep tweak   F7", Action::ApplyChosenDelta),
                            button("Discard tweaks", Action::DiscardDeltas),
                            button("Prev", Action::Scene(-1)),
                            button("Next", Action::Scene(1)),
                            back_to_scene_button(),
                        ],
                    ),
                ],
            ),
            // Middle row: hierarchy (left), canvas centre and
            // inspector (right) in Escena; one shell takes the
            // centre in spaces 2–4. Side panels keep their
            // width (`flex_shrink: 0`); the centre absorbs
            // whatever the window leaves.
            (
                Pickable::IGNORE,
                Node {
                    width: percent(100),
                    flex_grow: 1.0,
                    ..default()
                },
                children![
                    // TASK-818 hierarchy: rows are spawned by
                    // `refresh` from the active document; the
                    // panel is static chrome (edit-only) and
                    // pickable, so a press on panel background
                    // blocks the canvas pick behind it (AC4).
                    (
                        Chrome(false),
                        TreePanel,
                        Hovered::default(),
                        Pickable::default(),
                        Node {
                            // Shared with `room_camera::fit` (UI-S01):
                            // the fit discounts exactly this width.
                            width: px(super::super::room_camera::HIERARCHY_PANEL_WIDTH),
                            flex_shrink: 0.0,
                            padding: UiRect::axes(px(8), px(8)),
                            row_gap: px(4),
                            flex_direction: FlexDirection::Column,
                            ..default()
                        },
                        BackgroundColor(PANEL),
                        children![text("Hierarchy", 13., HINT)],
                    ),
                    (
                        CanvasSpacer,
                        Pickable::IGNORE,
                        Node {
                            flex_grow: 1.0,
                            ..default()
                        },
                    ),
                    // Inspector (right, stable): action buttons
                    // first in a fixed grid, then the selection
                    // data and the status line pinned below.
                    // Their lengths can no longer move any
                    // button (the old bottom bar grew/shrank
                    // with the inspector text on save/reopen).
                    (
                        Chrome(false),
                        InspectorPanel,
                        Hovered::default(),
                        Pickable::default(),
                        Node {
                            width: px(super::super::room_camera::INSPECTOR_PANEL_WIDTH),
                            flex_shrink: 0.0,
                            padding: UiRect::axes(px(10), px(10)),
                            row_gap: px(8),
                            flex_direction: FlexDirection::Column,
                            ..default()
                        },
                        BackgroundColor(PANEL),
                        children![
                            text("Inspector", 13., HINT),
                            (
                                Node {
                                    width: percent(100),
                                    column_gap: px(6),
                                    row_gap: px(6),
                                    flex_wrap: FlexWrap::Wrap,
                                    ..default()
                                },
                                children![
                                    button("Select   Tab", Action::Next),
                                    button("Eye", Action::ToggleVisibility),
                                    button("Raise", Action::RaiseDraw),
                                    button("Lower", Action::LowerDraw),
                                    button("Edit X   F7", Action::BeginFieldEdit(Axis::X)),
                                    button("Edit Y   F8", Action::BeginFieldEdit(Axis::Y)),
                                    button("Collide", Action::AddCollisionSelected),
                                    button("Zoom -", Action::ZoomOut),
                                    button("Zoom +", Action::ZoomIn),
                                    button("Fit   F", Action::FitView),
                                    button("Grid   G", Action::ToggleGrid),
                                    open_source_button(),
                                ],
                            ),
                            (
                                Label::Inspector,
                                Node {
                                    width: percent(100),
                                    ..default()
                                },
                                text("", 15., INK)
                            ),
                            text("Move: arrows   Shift: 10 px", 13., HINT),
                            (
                                Label::Status,
                                Node {
                                    width: percent(100),
                                    margin: UiRect {
                                        top: Val::Auto,
                                        ..default()
                                    },
                                    ..default()
                                },
                                text("", 13., HINT)
                            ),
                        ],
                    ),
                    // TASK-820: space 2 is its module's panel
                    // (same SpaceShell marker/visibility).
                    sprite_atlas::panel(),
                    // TASK-822: space 3 is its module's panel
                    // (same SpaceShell marker/visibility).
                    animation::panel(),
                    // TASK-824: space 4 is its module's panel
                    // (same SpaceShell marker/visibility).
                    rigging::rigging_shell(),
                ],
            ),
            // Scene resources (bottom strip, bounded by the
            // column): rows are spawned by `refresh`; the
            // strip grows only by shrinking the middle row,
            // never by covering another control.
            (
                Chrome(false),
                ResPanel,
                Hovered::default(),
                Pickable::default(),
                Node {
                    width: percent(100),
                    padding: UiRect::axes(px(8), px(6)),
                    column_gap: px(6),
                    row_gap: px(6),
                    flex_wrap: FlexWrap::Wrap,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(PANEL),
                children![text("Resources", 13., HINT)],
            ),
        ],
    ));
    commands.spawn((
        Chrome(true),
        Node {
            position_type: PositionType::Absolute,
            top: px(8),
            left: px(8),
            display: Display::None,
            ..default()
        },
        children![button("Stop   F5", Action::Toggle)],
    ));
}

use bevy::sprite::Anchor;

fn size(sprite: &Sprite, images: &Assets<Image>) -> Vec2 {
    sprite
        .custom_size
        .or_else(|| sprite.rect.map(|r| r.size()))
        .or_else(|| images.get(&sprite.image).map(|i| i.size_f32()))
        .unwrap_or_default()
}

pub(super) fn outline(
    state: Res<Studio>,
    mode: Res<PlayMode>,
    view: Option<Res<super::super::room_camera::EditorViewState>>,
    sprites: Query<(&SceneStableId, &Transform, &Sprite, &Anchor)>,
    images: Res<Assets<Image>>,
    mut gizmos: Gizmos,
) {
    if *mode != PlayMode::Edit {
        return;
    }
    // TASK-818 (UI-C11): the editorial grid, drawn in the same
    // gizmo pass as the selection outline. World Y stays up, so
    // the grid coincides with the inspector's coordinates.
    if view.as_ref().is_some_and(|v| v.grid) {
        for (a, b) in super::super::room_camera::grid_segments(640.0, 64.0) {
            gizmos.line_2d(a, b, Color::srgba(0.35, 0.55, 0.55, 0.35));
        }
    }
    let Some(selected) = state.selected_entity() else {
        return;
    };
    let Some((_, tf, sprite, anchor)) = sprites.iter().find(|(id, _, _, _)| selected["id"] == id.0)
    else {
        return;
    };
    let extents = size(sprite, &images);
    let point = |u: Vec2| {
        tf.transform_point(((u - Vec2::splat(0.5) - anchor.0) * extents).extend(0.))
            .truncate()
    };
    let corners = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(point);
    for (i, p) in corners.iter().enumerate() {
        for next in [(i + 1) % 4, (i + 3) % 4] {
            let d = corners[next] - *p;
            gizmos.line_2d(
                *p,
                *p + d.normalize_or_zero() * 10f32.min(d.length() * 0.32),
                Color::srgb(0.34, 1., 0.9),
            );
        }
    }
}

/// TASK-815 (UI-S12 ventana): persistent catalog rebuilt from
/// the project file (`scene_assets` in `project.json`, the
/// ADR-0008 source the web session uses) plus the set of
/// persistent ids it registered. A missing/unreadable project
/// file yields an empty catalog — callers then fall back to the
/// file-backed check below and say so, never inventing an id.
fn project_catalog(
    root: &std::path::Path,
) -> (
    editor_model::scene_asset_catalog::SceneAssetCatalog,
    std::collections::BTreeSet<String>,
) {
    let mut catalog = editor_model::scene_asset_catalog::SceneAssetCatalog::new();
    let mut persistent = std::collections::BTreeSet::new();
    let entries: Vec<serde_json::Value> = std::fs::read(root.join("project.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        .and_then(|value| value["scene_assets"].as_array().cloned())
        .unwrap_or_default();
    for entry in entries {
        if let Ok(entry) = serde_json::from_value::<
            editor_model::scene_asset_catalog::SceneAssetCatalogEntry,
        >(entry)
            && catalog.register(entry.clone()).is_ok()
        {
            persistent.insert(entry.asset_id);
        }
    }
    (catalog, persistent)
}

/// TASK-815 (UI-S12 ventana): does the asset file exist under
/// the same conventions the Sprite y Atlas panel resolves
/// (`resources/<path>`, project-relative, `resources/<name>`)?
/// The panel itself is file-based (TASK-820), so a use whose
/// PNG is on disk opens even when the project catalog has no
/// entry for it yet — the status line names both facts instead
/// of presenting the file as a persistent catalog identity.
fn source_file_exists(root: &std::path::Path, asset_path: &str) -> bool {
    let rel = std::path::Path::new(asset_path);
    let mut candidates = vec![root.join("resources").join(rel), root.join(rel)];
    if let Some(name) = rel.file_name() {
        candidates.push(root.join("resources").join(name));
    }
    candidates.iter().any(|path| path.is_file())
}

/// TASK-815 (UI-S12 ventana): resolve the selection's source
/// through the B05 service (`open_source_from_use`, untouched).
/// `Ok((opened, persistent))` — `persistent` is true only when
/// the resolved catalog id comes from `project.json`; a
/// file-backed resolution is reported as such, never as a
/// persistent identity. `Err(message)` is a ready-to-show
/// status for the negatives (no selection, no openable
/// reference, dangling reference): the caller must neither
/// navigate nor mutate anything.
fn open_source_from_selection(
    studio: &Studio,
) -> Result<(editor_application::reimport::OpenedSourceFromUse, bool), String> {
    use editor_application::reimport::{AssetIdentityError, open_source_from_use};
    let Some(entity_id) = studio.selected_id() else {
        return Err(
            "Sin selección: elige una entidad en Escena y pulsa «Abrir fuente desde el uso» (O)."
                .into(),
        );
    };
    let entity_name = studio
        .selected_entity()
        .and_then(|entity| entity["name"].as_str())
        .unwrap_or(&entity_id)
        .to_string();
    let unopenable = || {
        format!(
            "La entidad «{entity_name}» ({entity_id}) no tiene una referencia abrible: no se abrió ninguna fuente."
        )
    };
    let (mut catalog, persistent_ids) = project_catalog(&studio.root);
    let opened =
        open_source_from_use(&studio.doc, &entity_id, &catalog).map_err(|error| match error {
            AssetIdentityError::UnknownAsset { .. } => unopenable(),
            other => format!("No se pudo abrir la fuente de «{entity_name}»: {other}"),
        })?;
    if opened.dangling && source_file_exists(&studio.root, &opened.asset_path) {
        // File-backed source (see `source_file_exists`): register
        // a synthetic file entry only to re-resolve through the
        // same service; the persistent set still decides how the
        // id is named in the status line.
        let synthetic = editor_model::scene_asset_catalog::SceneAssetCatalogEntry {
            asset_id: format!("file:{}", opened.asset_path),
            logical_path: opened.asset_path.clone(),
            role: editor_model::scene_asset::SceneAssetRole::Actor,
            current_version: 1,
            tags: Vec::new(),
            created_at: 0,
            updated_at: 0,
            preview_resource: None,
        };
        let _ = catalog.register(synthetic);
        let reopened = open_source_from_use(&studio.doc, &entity_id, &catalog).map_err(
            |error| match error {
                AssetIdentityError::UnknownAsset { .. } => unopenable(),
                other => format!("No se pudo abrir la fuente de «{entity_name}»: {other}"),
            },
        )?;
        if !reopened.dangling {
            let persistent = reopened
                .catalog_asset_id
                .as_ref()
                .is_some_and(|id| persistent_ids.contains(id));
            return Ok((reopened, persistent));
        }
    }
    if opened.dangling {
        return Err(format!(
            "Referencia colgante: «{entity_name}» ({entity_id}) usa '{}', ausente del catálogo del proyecto y sin archivo; nada se abrió ni cambió.",
            opened.asset_path
        ));
    }
    let persistent = opened
        .catalog_asset_id
        .as_ref()
        .is_some_and(|id| persistent_ids.contains(id));
    Ok((opened, persistent))
}

/// TASK-815 (UI-S12 ventana): status line for a successful open
/// (named diagnostic, never a bare tab switch): space, asset,
/// catalog honesty, position snapshot and the clip→atlas lead
/// when the sprite binds one (Stanley → example atlas).
fn opened_source_message(
    opened: &editor_application::reimport::OpenedSourceFromUse,
    persistent: bool,
) -> String {
    use editor_application::reimport::SourceSpace;
    let space = match opened.space {
        SourceSpace::Sprite => "Sprite",
        SourceSpace::Atlas => "Atlas",
    };
    let id_note = match (&opened.catalog_asset_id, persistent) {
        (Some(id), true) => format!(" [catálogo {id}]"),
        (Some(_), false) => " [archivo en resources/, sin id en el catálogo]".to_string(),
        (None, _) => " [sin id en el catálogo]".to_string(),
    };
    let at = match opened.position {
        Some((x, y)) => format!(" @ ({x:.0},{y:.0})"),
        None => String::new(),
    };
    let mut message = format!(
        "Fuente {space} abierta desde «{}»: {}{id_note}{at}. Vuelve con «Volver a Escena» o la tecla 1.",
        opened.entity_name, opened.asset_path
    );
    if let (Some(clip), Some(atlas)) = (&opened.clip_name, &opened.atlas_path) {
        message.push_str(&format!(" Clip «{clip}» → atlas {atlas}."));
    }
    message
}

/// TASK-815 (UI-S12 ventana): consume the return snapshot —
/// reselect by stable id and report whether the position still
/// matches the open-time snapshot. A missing entity, a changed
/// scene or a moved position are named, never hidden. With no
/// snapshot, only the explicit back button announces it
/// (`announce_no_pending`); the manual tab/digit return stays
/// silent so plain space touring never rewrites the status.
fn restore_source_return(
    studio: &mut Studio,
    ret: Option<&mut SourceReturn>,
    announce_no_pending: bool,
) {
    let Some(ret) = ret else { return };
    let Some(snapshot) = ret.pending.take() else {
        if announce_no_pending {
            studio.status =
                "Sin fuente abierta desde un uso: no hay vuelta pendiente a Escena.".into();
        }
        return;
    };
    let space_name = match snapshot.space {
        editor_application::reimport::SourceSpace::Sprite => "Sprite",
        editor_application::reimport::SourceSpace::Atlas => "Atlas",
    };
    let from = format!("{space_name} '{}'", snapshot.asset_path);
    if studio.doc.scene_id != snapshot.scene_id {
        studio.status = format!(
            "Fuente cerrada ({from}, escena cambiada): «{}» ({}) no aplica aquí; selección sin restaurar.",
            snapshot.entity_name, snapshot.entity_id
        );
        return;
    }
    match studio.select_by_id(&snapshot.entity_id) {
        Ok(()) => {
            let now = studio
                .position_of(&snapshot.entity_id)
                .map(|point| (f64::from(point.x), f64::from(point.y)));
            studio.status = match (snapshot.position, now) {
                (Some((sx, sy)), Some((x, y)))
                    if (x - sx).abs() < 0.01 && (y - sy).abs() < 0.01 =>
                {
                    format!(
                        "Fuente cerrada ({from}): «{}» ({}) recuperado en ({sx:.0},{sy:.0}); selección y posición intactas.",
                        snapshot.entity_name, snapshot.entity_id
                    )
                }
                (Some((sx, sy)), Some((x, y))) => format!(
                    "Fuente cerrada ({from}): «{}» ({}) recuperado; posición actual ({x:.0},{y:.0}) ≠ snapshot ({sx:.0},{sy:.0}).",
                    snapshot.entity_name, snapshot.entity_id
                ),
                _ => format!(
                    "Fuente cerrada ({from}): «{}» ({}) recuperado; sin posición que comparar.",
                    snapshot.entity_name, snapshot.entity_id
                ),
            };
        }
        Err(_) => {
            studio.status = format!(
                "Fuente cerrada ({from}): la entidad «{}» ({}) ya no existe en la escena; selección sin restaurar.",
                snapshot.entity_name, snapshot.entity_id
            );
        }
    }
}

#[derive(SystemParam)]
pub(super) struct InputRes<'w> {
    s: ResMut<'w, Studio>,
    mode: Res<'w, PlayMode>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    // TASK-820/TASK-822: ResMut so the sprite and animation
    // panels can upload their canvases/previews.
    images: ResMut<'w, Assets<Image>>,
    // TASK-820: project root for the sprite panel's guarded
    // loads (optional: twin apps without identity fall back to
    // the scene path in the calling branch).
    identity: Option<Res<'w, PlayerIdentity>>,
    // TASK-815 (UI-S12 ventana): open-source return snapshot
    // (optional: twin apps without `setup` simply never open a
    // source from a use).
    source_return: Option<ResMut<'w, SourceReturn>>,
    // TASK-818 (UI-C08/C09/C10): manual editorial view. The
    // wheel zoom mutates it here (anchored at the cursor —
    // `Action::ZoomIn` carries no cursor payload) and the
    // sidecar poll below reads/writes it; keyboard zoom, pan
    // and fit keep flowing through dispatch. Optional so twin
    // apps that never registered the plugin stay inert.
    view: Option<ResMut<'w, super::super::room_camera::EditorViewState>>,
    // TASK-818 (UI-C09/C10) union: wheel events and the
    // frame-transient pan/sidecar locals ride this bundled
    // SystemParam (SpriteRes/AnimRes/RigRes pattern above) so
    // the TASK-815+818 union adds no bare `input` parameters.
    wheels: MessageReader<'w, bevy::input::mouse::MouseWheel>,
    pan_anchor: Local<'w, Option<Vec2>>,
    persist: Local<'w, ViewPersistCache>,
}

// TASK-820 (space 2) canvas query, aliased for readability
// (clippy::type_complexity).
type SpriteCanvasQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static sprite_atlas::Canvas,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static mut ImageNode,
        &'static mut Node,
    ),
>;

// TASK-822 (space 3) canvas query, aliased likewise. Union
// note: the Animation canvas/label queries
// carry `Without` filters for the SpriteAtlas markers so
// Bevy's access analysis sees them as disjoint from the
// space-2 queries (both write ImageNode/Node resp. Text;
// B0001 otherwise). `animation::tick` is generic over the
// filter for exactly this.
type AnimCanvasQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static animation::Canvas,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static mut ImageNode,
        &'static mut Node,
    ),
    Without<sprite_atlas::Canvas>,
>;

// TASK-820/TASK-822 union: with both panels registered here,
// `input`'s bare params summed past Bevy's system-parameter
// limit (each lane alone fit), so each panel's params ride
// one bundled SystemParam instead (consumed only by its
// bounded branch below; inert elsewhere). Future spaces
// register the same way.
#[derive(SystemParam)]
pub(super) struct SpriteRes<'w, 's> {
    state: Option<ResMut<'w, sprite_atlas::State>>,
    canvas: SpriteCanvasQuery<'w, 's>,
    labels: Query<'w, 's, (&'static sprite_atlas::Label, &'static mut Text)>,
}

#[derive(SystemParam)]
pub(super) struct AnimRes<'w, 's> {
    commands: Commands<'w, 's>,
    state: Option<ResMut<'w, animation::State>>,
    canvas: AnimCanvasQuery<'w, 's>,
    labels:
        Query<'w, 's, (&'static animation::Label, &'static mut Text), Without<sprite_atlas::Label>>,
    hosts: Query<'w, 's, (Entity, &'static animation::Host, Option<&'static Children>)>,
}

// TASK-824 (space 4) label query, aliased for readability
// (clippy::type_complexity). The `Without` filters for the
// space-2/3 label markers make Bevy's access analysis see
// it as disjoint from both (all three write `Text`
// mutably; B0001 otherwise).
type RigLabelQuery<'w, 's> = Query<
    'w,
    's,
    (&'static rigging::RigLabel, &'static mut Text),
    (Without<sprite_atlas::Label>, Without<animation::Label>),
>;

// TASK-824 (space 4) panel params, bundled likewise.
// Consumed only by the Rigging arm below; inert elsewhere.
#[derive(SystemParam)]
pub(super) struct RigRes<'w, 's> {
    commands: Commands<'w, 's>,
    state: Option<ResMut<'w, rigging::RiggingState>>,
    host: Query<'w, 's, Entity, With<rigging::RigPanelHost>>,
    rows: Query<'w, 's, (Entity, &'static rigging::RigBoneRow)>,
    labels: RigLabelQuery<'w, 's>,
}

// One query for tools and space tabs: both mutate
// `BackgroundColor`, so separate queries would conflict
// (B0001). An entity carries at most one of the markers.
// Aliased so the `input` signature stays readable
// (clippy::type_complexity).
type ToolsQuery<'w, 's, 'a, 'b, 'c, 'd, 'e, 'f, 'g, 'h, 'i, 'j> = Query<
    'w,
    's,
    (
        Option<&'a Tool>,
        Option<&'b SpaceTab>,
        Option<&'c sprite_atlas::Button>,
        Option<&'d animation::Button>,
        Option<&'e rigging::RigButton>,
        Option<&'f mut BorderColor>,
        &'g Hovered,
        &'h mut BackgroundColor,
        Option<&'i OpenSourceFromUseButton>,
        Option<&'j BackToSceneButton>,
    ),
>;

// TASK-818 (UI-C08) last-persisted-view snapshot: the poll at
// the top of `input` writes the project sidecar only when the
// live view moves away from this snapshot, and loads it only
// on a scene change with no in-session stash entry (the
// `studio.rs` stash restore always wins inside a session; its
// first-visit default — the auto-fit — stands for scenes with
// no sidecar entry, so new scenes are never pre-panned).
#[derive(Clone, Default)]
pub(super) struct ViewPersistCache {
    scene: Option<PathBuf>,
    pan: Vec2,
    zoom: f32,
    manual: bool,
    grid: bool,
    primed: bool,
}

impl ViewPersistCache {
    fn snapshot(&mut self, view: &super::super::room_camera::EditorViewState) {
        self.pan = view.pan;
        self.zoom = view.zoom;
        self.manual = view.manual;
        self.grid = view.grid;
        self.primed = true;
    }

    fn matches(&self, view: &super::super::room_camera::EditorViewState) -> bool {
        self.primed
            && self.pan == view.pan
            && self.zoom == view.zoom
            && self.manual == view.manual
            && self.grid == view.grid
    }
}

// TASK-818 adds typed-text + panel-hover params (9 total):
// the input arbitration reads/writes them in one pass.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn input(
    res: InputRes,
    mut close: MessageReader<WindowCloseRequested>,
    mut drops: MessageReader<FileDragAndDrop>,
    mut texts: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut tools: ToolsQuery<'_, '_, '_, '_, '_, '_, '_, '_, '_, '_, '_, '_>,
    mut space: Option<ResMut<ActiveSpace>>,
    panels: Query<&Hovered, With<Chrome>>,
    camera: Query<(&Camera, &GlobalTransform, &Projection), With<Camera2d>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    sprites: Query<(&SceneStableId, &Transform, &Sprite, &Anchor, &Visibility)>,
    // TASK-820/TASK-822/TASK-824: bundled panel params
    // (SpriteRes / AnimRes / RigRes above; inert outside
    // their branches).
    sprite_res: SpriteRes<'_, '_>,
    mut anim_res: AnimRes<'_, '_>,
    mut rig_res: RigRes<'_, '_>,
) {
    let InputRes {
        mut s,
        mode,
        keys,
        mouse,
        mut images,
        identity,
        mut source_return,
        mut view,
        mut wheels,
        mut pan_anchor,
        mut persist,
    } = res;
    // TASK-818 (UI-C08): sidecar poll, deliberately before
    // every early return below (Playing, other spaces, field
    // edits, quitting) so the latest manual view reaches disk
    // in the same frame the window closes. Writes happen only
    // on change; loads only on a scene change whose document
    // has no in-session stash entry, which is exactly the
    // first-visit case `studio.rs` otherwise resets to the
    // auto-fit. No project root (twin apps) means no disk I/O.
    if let Some(view) = view.as_deref_mut() {
        let project_dir = identity.as_ref().map_or_else(
            || {
                s.scene_path
                    .parent()
                    .and_then(|scenes| scenes.parent())
                    .map(|root| root.to_path_buf())
                    .unwrap_or_default()
            },
            |identity| identity.project_dir.clone(),
        );
        if !project_dir.as_os_str().is_empty() {
            let scene = s.scene_path.clone();
            if persist.scene.as_deref() != Some(scene.as_path()) {
                if !s.view_stash.contains_key(&scene)
                    && let Some(saved) =
                        super::super::room_camera::load_persisted_view(&project_dir, &scene)
                {
                    *view = saved;
                }
                persist.scene = Some(scene);
                persist.snapshot(view);
            } else if !persist.matches(view) {
                if let Err(e) =
                    super::super::room_camera::store_persisted_view(&project_dir, &scene, view)
                {
                    eprintln!("studio: editorial view not persisted: {e}");
                }
                persist.snapshot(view);
            }
        }
    }
    // TASK-822: in Animacion the panel owns typed text (its
    // exposure/marker/rename fields); `animation::tick`
    // drains the messages there, so they never reach the
    // inspector buffer or leak into the next edit.
    let in_animation = space
        .as_ref()
        .is_some_and(|sp| sp.0 == StudioSpace::Animation);
    // TASK-818 (UI-C06): typed inspector text accumulates in
    // the field-edit buffer only. Text arriving outside an
    // edit is drained and discarded, so it can never leak into
    // the next edit (or anywhere else).
    if in_animation {
        // Drained by animation::tick below.
    } else if s.field_edit.is_some() {
        for event in texts.read() {
            if event.state != bevy::input::ButtonState::Pressed {
                continue;
            }
            if event.key_code == KeyCode::Backspace {
                if let Some(edit) = &mut s.field_edit {
                    edit.buffer.pop();
                }
            } else if let Some(text) = &event.text {
                let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                if let Some(edit) = &mut s.field_edit {
                    edit.buffer.push_str(&clean);
                }
            }
        }
    } else {
        texts.read().count();
    }
    let editing = s.field_edit.is_some();
    let editing_axis = s.field_edit.as_ref().map(|e| e.axis);
    let panel_hovered = panels.iter().any(|hover| hover.0);
    let ctrl = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let key = |k| keys.just_pressed(k);
    let click = mouse.just_pressed(MouseButton::Left);
    // TASK-818 (UI-C09): releasing the middle button ends the
    // hand pan; the next press re-anchors from its own pixel.
    if mouse.just_released(MouseButton::Middle) {
        *pan_anchor = None;
    }
    // History availability (UI-C14): empty directions render dimmed.
    // TASK-817: draft recovery and recents dim the same way
    // when there is nothing to recover/open.
    // TASK-819: the apply-back choice dims by policy
    // eligibility — Keep needs an eligible pending delta,
    // Discard needs any pending delta.
    let (can_undo, can_redo) = (s.can_undo(), s.can_redo());
    let (can_raise, can_lower) = (s.can_raise(), s.can_lower());
    let (has_draft, has_recents) = (s.pending_draft.is_some(), !s.recents.is_empty());
    let (has_eligible_tweak, has_tweaks) =
        (s.has_eligible_pending_delta(), !s.pending_deltas.is_empty());
    let help_open = s.help;
    // TASK-819 (E1-03 R07): space tabs and digit keys switch
    // the active authoring space. Both write only the local
    // `ActiveSpace` resource — no `Action` is dispatched, so
    // selection, camera and draft (owned by `studio.rs`) are
    // conserved across the round-trip by construction. Guards
    // mirror the other authoring controls: inactive while
    // Playing (B02), while help is open, while a field edit
    // owns the keyboard (digits type numbers there), and
    // during a canvas gesture.
    let active_space = space.as_ref().map_or(StudioSpace::Scene, |s| s.0);
    // TASK-818 (UI-C10): wheel over the canvas zooms, anchored
    // at the cursor when the camera resolves it (centred
    // otherwise). One notch (one line) is the keyboard ZoomIn
    // step, x1.25; pixel-unit wheels divide by the conventional
    // 100px-per-line. The events are always drained first, so
    // a turn in a guarded state (Playing, another space, a
    // field edit, help, over a side panel, mid entity-gesture)
    // can never fire late. Zoom mutates only the editorial
    // view — entities and the document stay untouched, and
    // =/-/F/buttons keep their dispatch paths intact.
    let wheel_lines: f32 = wheels
        .read()
        .map(|e| {
            if e.unit == bevy::input::mouse::MouseScrollUnit::Line {
                e.y
            } else {
                e.y / 100.0
            }
        })
        .sum();
    if wheel_lines != 0.0
        && *mode != PlayMode::Playing
        && active_space == StudioSpace::Scene
        && !editing
        && !help_open
        && !panel_hovered
        && s.gesture.is_none()
        && let Some(view) = view.as_deref_mut()
    {
        let factor = 1.25f32.powf(wheel_lines.clamp(-10.0, 10.0));
        let anchor = windows
            .single()
            .ok()
            .and_then(|window| window.cursor_position())
            .and_then(|cursor| {
                let (camera, transform, _) = camera.single().ok()?;
                let world = camera.viewport_to_world_2d(transform, cursor).ok()?;
                Some(world - transform.translation().truncate())
            })
            .unwrap_or(Vec2::ZERO);
        view.zoom_at(factor, anchor);
    }
    let mut clicked = None;
    let mut tab_clicked = None;
    let mut sprite_clicked = None;
    let mut anim_clicked = None;
    let mut rig_clicked = None;
    let mut open_clicked = false;
    let mut back_clicked = false;
    for (
        tool,
        tab,
        sprite_btn,
        anim_btn,
        rig_button,
        mut sprite_border,
        hover,
        mut color,
        open_btn,
        back_btn,
    ) in &mut tools
    {
        if let Some(tab) = tab {
            let tint = if tab.0 == active_space {
                TEAL
            } else if hover.0 {
                Color::srgb(0.18, 0.42, 0.55)
            } else {
                BUTTON
            };
            if color.0 != tint {
                color.0 = tint
            }
            if hover.0 && click {
                tab_clicked = Some(tab.0)
            }
            continue;
        }
        // TASK-820: space-2 panel buttons. Swatches own their
        // background (the palette color) and active border
        // (UI-T05); other buttons tint like tools. The action
        // itself runs in the SpriteAtlas branch below — never
        // through `Action` (that enum lives in studio.rs).
        if let Some(btn) = sprite_btn {
            let kind = btn.0;
            match kind {
                sprite_atlas::Kind::Swatch(i) => {
                    let c = sprite_res
                        .state
                        .as_ref()
                        .map_or([128, 128, 128, 255], |st| st.palette_color(i));
                    let bg =
                        Color::srgb(c[0] as f32 / 255., c[1] as f32 / 255., c[2] as f32 / 255.);
                    if color.0 != bg {
                        color.0 = bg
                    }
                    if let Some(border) = sprite_border.as_deref_mut() {
                        let active = sprite_res.state.as_ref().is_some_and(|st| {
                            st.tool() == sprite_atlas::Tool::Pencil && st.color() == c
                        });
                        let want = if active {
                            BorderColor::from(TEAL)
                        } else {
                            BorderColor::DEFAULT
                        };
                        if *border != want {
                            *border = want
                        }
                    }
                }
                _ => {
                    let active_tool = sprite_res.state.as_ref().is_some_and(|st| {
                        (matches!(kind, sprite_atlas::Kind::Pencil)
                            && st.tool() == sprite_atlas::Tool::Pencil)
                            || (matches!(kind, sprite_atlas::Kind::Eraser)
                                && st.tool() == sprite_atlas::Tool::Eraser)
                    });
                    let tint = if hover.0 {
                        Color::srgb(0.18, 0.42, 0.55)
                    } else if active_tool || matches!(kind, sprite_atlas::Kind::Regenerate) {
                        TEAL
                    } else {
                        BUTTON
                    };
                    if color.0 != tint {
                        color.0 = tint
                    }
                }
            }
            if hover.0 && click {
                sprite_clicked = Some(kind)
            }
            continue;
        }
        // TASK-822: space-3 panel buttons. Active state
        // (playing, loop, speed, onion, current frame/clip)
        // tints teal through the module's own predicate; the
        // action itself runs in `animation::tick` — never
        // through `Action` (that enum lives in studio.rs).
        if let Some(btn) = anim_btn {
            let active = anim_res
                .state
                .as_ref()
                .is_some_and(|st| animation::button_active(st, &btn.0));
            let tint = if hover.0 {
                Color::srgb(0.18, 0.42, 0.55)
            } else if active {
                TEAL
            } else {
                BUTTON
            };
            if color.0 != tint {
                color.0 = tint
            }
            if hover.0 && click {
                anim_clicked = Some(btn.0.clone())
            }
            continue;
        }
        // TASK-824: rigging buttons share this loop (same
        // BackgroundColor ownership); the selected bone row
        // tints teal like the active tab, clicks resolve
        // here and act in the space-4 arm below.
        if let Some(rig_button) = rig_button {
            let selected = matches!(
                rig_button,
                rigging::RigButton::Bone(id)
                    if rig_res.state.as_deref().and_then(|st| st.selected.as_deref())
                        == Some(id.as_str())
            );
            let tint = if selected {
                TEAL
            } else if hover.0 {
                Color::srgb(0.18, 0.42, 0.55)
            } else {
                BUTTON
            };
            if color.0 != tint {
                color.0 = tint
            }
            if hover.0 && click {
                rig_clicked = Some(rig_button.clone())
            }
            continue;
        }
        // TASK-815 (UI-S12 ventana): open-source round-trip
        // buttons share this loop (same BackgroundColor
        // ownership). Open dims without a selection, back dims
        // without a pending return; the actions themselves run
        // in the bounded block below — never through `Action`.
        if open_btn.is_some() {
            let tint = if hover.0 {
                Color::srgb(0.18, 0.42, 0.55)
            } else if s.selected_id().is_none() {
                Color::srgb(0.08, 0.10, 0.13)
            } else {
                BUTTON
            };
            if color.0 != tint {
                color.0 = tint
            }
            if hover.0 && click {
                open_clicked = true
            }
            continue;
        }
        if back_btn.is_some() {
            let pending = source_return
                .as_ref()
                .is_some_and(|ret| ret.pending.is_some());
            let tint = if hover.0 {
                Color::srgb(0.18, 0.42, 0.55)
            } else if !pending {
                Color::srgb(0.08, 0.10, 0.13)
            } else {
                TEAL
            };
            if color.0 != tint {
                color.0 = tint
            }
            if hover.0 && click {
                back_clicked = true
            }
            continue;
        }
        let Some(tool) = tool else { continue };
        let tint = if hover.0 {
            Color::srgb(0.18, 0.42, 0.55)
        } else if (matches!(tool.0, Action::Undo) && !can_undo)
            || (matches!(tool.0, Action::Redo) && !can_redo)
            || (matches!(tool.0, Action::RaiseDraw) && !can_raise)
            || (matches!(tool.0, Action::LowerDraw) && !can_lower)
            || (matches!(tool.0, Action::RecoverDraft | Action::DiscardDraft) && !has_draft)
            || (matches!(tool.0, Action::OpenMostRecent) && !has_recents)
            || (matches!(tool.0, Action::ApplyChosenDelta) && !has_eligible_tweak)
            || (matches!(tool.0, Action::DiscardDeltas) && !has_tweaks)
        {
            Color::srgb(0.08, 0.10, 0.13)
        } else if matches!(tool.0, Action::Toggle)
            || matches!(tool.0, Action::BeginFieldEdit(axis) if editing_axis == Some(axis))
        {
            TEAL
        } else {
            BUTTON
        };
        if color.0 != tint {
            color.0 = tint
        }
        if hover.0 && click {
            clicked = Some(tool.0.clone())
        }
    }
    // TASK-822: a panel text edit owns the keyboard exactly
    // like the inspector field edit (digits type numbers in
    // exposure/marker fields instead of switching spaces).
    let anim_editing = anim_res.state.as_ref().is_some_and(|st| st.is_editing());
    // TASK-815 (UI-S12 ventana): a SpriteAtlas → Escena return
    // (tab or digit 1) restores the open-source snapshot when
    // one is pending — the manual space round-trip alone never
    // touched selection, and the snapshot makes the recovery
    // explicit and reported instead of inferred.
    let mut restore_pending = false;
    if let Some(space) = space.as_mut()
        && *mode != PlayMode::Playing
        && !help_open
        && !editing
        && !anim_editing
        && s.gesture.is_none()
    {
        if let Some(tab) = tab_clicked {
            if tab == StudioSpace::Scene && space.0 == StudioSpace::SpriteAtlas {
                restore_pending = true;
            }
            space.0 = tab;
        }
        for digit in [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
        ] {
            if key(digit) {
                let target = StudioSpace::from_digit(digit).unwrap_or(StudioSpace::Scene);
                if target == StudioSpace::Scene && space.0 == StudioSpace::SpriteAtlas {
                    restore_pending = true;
                }
                space.0 = target;
            }
        }
    }
    // TASK-815 (UI-S12 ventana): open-source round-trip actions.
    // Open (button or plain `O`) runs only in Escena — its button
    // lives in the inspector — and resolves the selection through
    // the B05 service; negatives only set the status line (no
    // navigation, no mutation). Back (top-bar button) returns to
    // Escena from any space and restores the snapshot. Guards
    // mirror the space tabs above.
    let round_trip_guards = *mode != PlayMode::Playing
        && !help_open
        && !editing
        && !anim_editing
        && s.gesture.is_none();
    let space_now = space.as_ref().map_or(StudioSpace::Scene, |sp| sp.0);
    if round_trip_guards && space_now == StudioSpace::Scene && (open_clicked || key(KeyCode::KeyO))
    {
        match open_source_from_selection(&s) {
            Ok((opened, persistent)) => {
                if let Some(ret) = source_return.as_deref_mut() {
                    ret.pending = Some(SourceReturnSnapshot {
                        scene_id: opened.scene_id.clone(),
                        entity_id: opened.entity_id.clone(),
                        entity_name: opened.entity_name.clone(),
                        position: opened.position,
                        asset_path: opened.asset_path.clone(),
                        space: opened.space,
                    });
                }
                if let Some(space) = space.as_mut() {
                    space.0 = StudioSpace::SpriteAtlas;
                }
                s.status = opened_source_message(&opened, persistent);
            }
            Err(message) => s.status = message,
        }
    } else if round_trip_guards && back_clicked {
        if let Some(space) = space.as_mut() {
            space.0 = StudioSpace::Scene;
        }
        restore_source_return(&mut s, source_return.as_deref_mut(), true);
    } else if restore_pending {
        restore_source_return(&mut s, source_return.as_deref_mut(), false);
    }
    let active_space = space.as_ref().map_or(StudioSpace::Scene, |s| s.0);
    // TASK-812: while Playing the edit chrome is inactive —
    // only the Play/Stop toggle (the visible Stop button) may
    // dispatch from a click. Every other tool is dropped here
    // instead of reaching dispatch as a rejected edit.
    // TASK-817: help likewise admits only its own toggle.
    // TASK-819: in spaces 2–4 the Escena panels are hidden, so
    // only top-bar tools may dispatch from a click.
    let clicked = clicked.filter(|action| {
        (!help_open || matches!(action, Action::ToggleHelp))
            && (*mode != PlayMode::Playing || matches!(action, Action::Toggle | Action::ToggleHelp))
            && (active_space == StudioSpace::Scene
                || matches!(
                    action,
                    Action::Toggle
                        | Action::Save
                        | Action::Undo
                        | Action::Redo
                        | Action::Reload
                        | Action::Build
                        | Action::OpenMostRecent
                        | Action::RecoverDraft
                        | Action::DiscardDraft
                        | Action::ToggleHelp
                        | Action::ApplyChosenDelta
                        | Action::DiscardDeltas
                        | Action::Scene(_)
                ))
    });
    let drop = drops.read().find_map(|e| {
        if let FileDragAndDrop::DroppedFile { path_buf, .. } = e {
            Some(path_buf.clone())
        } else {
            None
        }
    });
    // TASK-822: while a panel text edit is open, Escape
    // cancels the edit and typed letters (incl. Q) belong to
    // the field — neither may quit. Window close still quits.
    let action = if close.read().count() > 0
        || (!anim_editing && (key(KeyCode::Escape) || key(KeyCode::KeyQ)))
    {
        Action::Quit
    } else if key(KeyCode::F1) {
        Action::ToggleHelp
    } else if key(KeyCode::F5) {
        Action::Toggle
    } else if let Some(action) = clicked {
        action
    } else if *mode == PlayMode::Playing {
        return;
    } else if active_space == StudioSpace::SpriteAtlas {
        // TASK-820: space 2 is owned by its module (paint,
        // regenerate, palette). Escena shortcuts stay inactive
        // here exactly as in the other shells; Quit/F1/F5 and
        // top-bar clicks already ran above.
        let project_dir = identity.as_ref().map_or_else(
            || {
                s.scene_path
                    .parent()
                    .and_then(|scenes| scenes.parent())
                    .map(|root| root.to_path_buf())
                    .unwrap_or_default()
            },
            |identity| identity.project_dir.clone(),
        );
        let sprite_cursor = windows.single().ok().and_then(|window| {
            window
                .cursor_position()
                .map(|pos| (pos, window.scale_factor()))
        });
        sprite_atlas::tick(
            sprite_res.state,
            &mut s,
            &project_dir,
            &keys,
            &mouse,
            sprite_cursor,
            editing,
            sprite_clicked,
            &mut images,
            sprite_res.canvas,
            sprite_res.labels,
        );
        return;
    } else if active_space == StudioSpace::Animation {
        // TASK-822: space 3 is owned by its module (clip
        // library, transport, exposures, markers). Escena
        // shortcuts stay inactive here exactly as in the
        // other shells; Quit/F1/F5 and top-bar clicks already
        // ran above. Panel clicks/drains live in the module.
        animation::tick(
            anim_res.state,
            &mut s,
            &keys,
            &mut texts,
            &mut anim_res.commands,
            &mut images,
            anim_res.canvas,
            anim_res.labels,
            &anim_res.hosts,
            anim_clicked,
        );
        return;
    } else if active_space != StudioSpace::Scene {
        // TASK-819: spaces 2–4 are shells in this lane — the
        // Escena canvas shortcuts, drops and picks below them
        // stay inactive until Digit1/a tab returns to Escena.
        // Quit/F1/F5 and top-bar clicks already ran above.
        // TASK-824 (E4-01 R07): space 4 has real content —
        // its arm resolves panel clicks/keys against the
        // document via RigService (same guards as tabs).
        if active_space == StudioSpace::Rigging
            && *mode != PlayMode::Playing
            && !help_open
            && !editing
            && let Some(st) = rig_res.state.as_deref_mut()
        {
            let host = rig_res.host.single().ok();
            rigging::handle(
                &mut rig_res.commands,
                &mut s,
                st,
                host,
                &mut rig_res.rows,
                &mut rig_res.labels,
                rig_clicked,
                &keys,
                shift,
            );
        }
        return;
    } else if let Some(file) = drop {
        // TASK-818 (AC1): a PNG drop places a new entity; any
        // other file keeps the open behavior. Bevy 0.20.1's
        // DroppedFile carries no position, so the placement
        // point is the window cursor right now (world origin
        // when no cursor is available) — the entity lands
        // selected and can be dragged/typed to its final spot.
        if file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            let world_pos = windows
                .single()
                .ok()
                .and_then(|window| window.cursor_position())
                .and_then(|cursor| {
                    let (camera, transform, _) = camera.single().ok()?;
                    camera.viewport_to_world_2d(transform, cursor).ok()
                })
                .unwrap_or(Vec2::ZERO);
            Action::PlaceFile(file, world_pos)
        } else {
            Action::Open(file)
        }
    } else if editing && key(KeyCode::Enter) {
        // TASK-818 (UI-C06): typing a number never reaches the
        // canvas shortcuts below (arrows, Tab-select, F keys).
        Action::CommitFieldEdit
    } else if editing && key(KeyCode::Tab) {
        Action::AdvanceFieldEdit
    } else if editing {
        return;
    } else if key(KeyCode::KeyF) {
        Action::FitView
    } else if key(KeyCode::KeyG) {
        Action::ToggleGrid
    } else if key(KeyCode::Equal) {
        Action::ZoomIn
    } else if key(KeyCode::Minus) {
        Action::ZoomOut
    } else if shift && key(KeyCode::F7) {
        // TASK-819: discard every harvested runtime tweak.
        // Checked before the plain-F7 branches below so
        // Shift+F7 can never open the TASK-818 field edit.
        Action::DiscardDeltas
    } else if key(KeyCode::F7) && s.has_eligible_pending_delta() {
        // TASK-819 (E1-03): right after Stop, F7 keeps the one
        // policy-eligible runtime tweak. Contextual arbitration
        // with TASK-818: with no eligible tweak pending, plain
        // F7 keeps its E1-02 meaning (open the X field edit).
        Action::ApplyChosenDelta
    } else if key(KeyCode::F7) {
        Action::BeginFieldEdit(Axis::X)
    } else if key(KeyCode::F8) {
        Action::BeginFieldEdit(Axis::Y)
    } else if key(KeyCode::Tab) {
        Action::Next
    } else if key(KeyCode::PageUp) {
        Action::Scene(-1)
    } else if key(KeyCode::PageDown) {
        Action::Scene(1)
    } else if key(KeyCode::F6) {
        Action::Reload
    } else if key(KeyCode::F9) {
        Action::Build
    } else if key(KeyCode::F2) {
        // TASK-817: resolve an armed project change.
        Action::SwitchSave
    } else if key(KeyCode::F3) {
        Action::SwitchDiscard
    } else if key(KeyCode::F4) {
        Action::SwitchCancel
    } else if ctrl && key(KeyCode::KeyS) {
        Action::Save
    } else if ctrl
        && (key(KeyCode::KeyY)
            || (keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) && key(KeyCode::KeyZ)))
    {
        Action::Redo
    } else if ctrl && key(KeyCode::KeyZ) {
        Action::Undo
    } else if key(KeyCode::Enter) && s.gesture.is_some() {
        Action::ConfirmGesture
    } else if s.gesture.is_some() {
        // Pointer held after a canvas press (UI-C15): move previews
        // the gesture; releasing the button confirms it as one
        // transaction. Escape never reaches here (mapped to Quit
        // above, which dispatch turns into a gesture cancel).
        if mouse.just_released(MouseButton::Left) {
            Action::ConfirmGesture
        } else if mouse.pressed(MouseButton::Left) {
            let Ok(window) = windows.single() else { return };
            let Some(cursor) = window.cursor_position() else {
                return;
            };
            let Ok((camera, transform, _)) = camera.single() else {
                return;
            };
            let Ok(world_pos) = camera.viewport_to_world_2d(transform, cursor) else {
                return;
            };
            Action::DragTo(world_pos)
        } else {
            return;
        }
    } else if mouse.pressed(MouseButton::Middle) {
        // TASK-818 (UI-C09): hand pan with the middle button
        // (paridad E1-02: «Arrastrar con mano o botón
        // central»). It runs after the entity-gesture branch
        // and before the left-click pick, so it can never
        // start or join an entity drag: left-drag on an entity
        // still moves it (UI-S08), left-drag on empty canvas
        // still grabs whatever entity is under the cursor, and
        // this gesture only ever dispatches PanBy — entities,
        // documents and history stay untouched. Alt+arrows pan
        // in the final branch remains the keyboard twin. The
        // press frame only anchors (a middle click without
        // motion must not seize the manual view); a press that
        // starts over a side panel never anchors, while an
        // anchored drag continues across panels like a grabbed
        // canvas. Gesture documented for users in the F1 help
        // line (studio.rs status) — see the TASK-818 evidence.
        let Ok(window) = windows.single() else {
            return;
        };
        let Some(cursor) = window.cursor_position() else {
            return;
        };
        if mouse.just_pressed(MouseButton::Middle) {
            if canvas_blocked_by_panel(panel_hovered, false) {
                return;
            }
            *pan_anchor = Some(cursor);
            return;
        }
        let Some(last) = *pan_anchor else {
            return;
        };
        *pan_anchor = Some(cursor);
        if help_open {
            return;
        }
        let Ok((_, _, projection)) = camera.single() else {
            return;
        };
        let Projection::Orthographic(ortho) = projection else {
            return;
        };
        Action::PanBy(super::super::room_camera::screen_drag_pan_delta(
            last,
            cursor,
            ortho.scale,
        ))
    } else if click && !canvas_blocked_by_panel(panel_hovered, s.gesture.is_some()) {
        let Ok(window) = windows.single() else { return };
        let Some(cursor) = window.cursor_position() else {
            return;
        };
        let Ok((camera, transform, _)) = camera.single() else {
            return;
        };
        let Ok(world_pos) = camera.viewport_to_world_2d(transform, cursor) else {
            return;
        };
        let Some((id, ..)) = sprites
            .iter()
            .filter(|(_, tf, sprite, anchor, visible)| {
                if **visible == Visibility::Hidden {
                    return false;
                }
                let sz = size(sprite, &images) * tf.scale.truncate();
                let delta = tf.rotation.inverse() * (world_pos.extend(0.) - tf.translation);
                (delta.truncate() + anchor.0 * sz)
                    .abs()
                    .cmple(sz.abs() * 0.5)
                    .all()
            })
            .max_by(|a, b| a.1.translation.z.total_cmp(&b.1.translation.z))
        else {
            return;
        };
        // A canvas press selects and opens a gesture: releasing
        // without moving confirms a no-op, dragging previews and
        // confirms as one transaction (see the gesture branch).
        Action::BeginGesture(id.0.clone())
    } else {
        let dir = Vec2::new(
            (key(KeyCode::ArrowRight) as i32 - key(KeyCode::ArrowLeft) as i32) as f32,
            (key(KeyCode::ArrowUp) as i32 - key(KeyCode::ArrowDown) as i32) as f32,
        );
        if dir == Vec2::ZERO {
            return;
        }
        // TASK-818 (UI-C09 dispatch path): Alt+arrows pan the
        // editorial view instead of moving the entity — the
        // keyboard twin of the middle-button hand pan above.
        if keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) {
            Action::PanBy(dir * 10.0)
        } else {
            Action::Move(
                dir * if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
                    10.
                } else {
                    1.
                },
            )
        }
    };
    // TASK-817 (UI-C05 negative): while help is open, canvas
    // shortcuts never reach dispatch — only closing help (F1,
    // Esc/close) or quitting through the gated paths may.
    if help_open && !matches!(action, Action::ToggleHelp | Action::Quit) {
        return;
    }
    s.next = Some(action);
}

#[derive(SystemParam)]
pub(super) struct RefreshRes<'w> {
    rate: Res<'w, frame_rate::WindowRate>,
    s: Res<'w, Studio>,
    mode: Res<'w, PlayMode>,
    identity: Res<'w, PlayerIdentity>,
    state: Res<'w, PlayerWindowState>,
    score: Res<'w, MatchState>,
    space: Option<Res<'w, ActiveSpace>>,
}

/// Last tree signature `refresh` built rows for (TASK-818):
/// scene path + entity ids/names/visibility in order. Position
/// changes (drags, nudges, typed edits) deliberately do not
/// enter the signature, so typing never rebuilds the tree (AC5).
#[derive(Default)]
pub(super) struct TreeState {
    signature: String,
}

// TASK-818 adds tree/resource row params (9 total): rebuild
// and highlight read the same row query in one pass.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn refresh(
    res: RefreshRes,
    mut commands: Commands,
    mut tree_state: Local<TreeState>,
    mut labels: Query<(&Label, &mut Text)>,
    // One query owns every chrome `Node`: the old bars query
    // plus separate shell/spacer queries would both mutate
    // `Node` (B0001). Markers decide each entity's display.
    mut chrome_nodes: Query<(
        Option<&Chrome>,
        Option<&TreePanel>,
        Option<&InspectorPanel>,
        Option<&ResPanel>,
        Option<&SpaceShell>,
        Option<&CanvasSpacer>,
        &mut Node,
    )>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    tree_panel: Query<Entity, With<TreePanel>>,
    res_panel: Query<Entity, With<ResPanel>>,
    // One query for both row kinds: separate TreeRow/ResRow
    // queries would both mutate BackgroundColor (B0001).
    mut rows: Query<(
        Entity,
        Option<&TreeRow>,
        Option<&ResRow>,
        Option<&Hovered>,
        &mut BackgroundColor,
    )>,
) {
    let RefreshRes {
        rate,
        s,
        mode,
        identity,
        state,
        score,
        space,
    } = res;
    let playing = *mode == PlayMode::Playing;
    let suffix = if s.dirty { " *" } else { "" };
    let status = if playing {
        if state.terminal {
            score.outcome.as_str()
        } else if state.paused {
            "Paused"
        } else {
            "Play"
        }
    } else {
        "Edit"
    };
    let title = format!(
        "Bevy 2D Studio - {} / {}{} - {status}{}",
        identity.project_name, identity.scene_name, suffix, rate.suffix
    );
    for mut window in &mut windows {
        if window.title != title {
            window.title = title.clone()
        }
    }
    // TASK-819: edit chrome is visible when not Playing (or
    // while the close confirmation reopens it, as before);
    // the Escena side panels and resource strip additionally
    // require the Scene space, and each shell shows only in
    // its own space. Runs before the Playing early-return so
    // a shell set in Edit can never stay visible over Play.
    let edit_visible = !(playing && !s.confirm_close);
    let active_space = space.as_ref().map_or(StudioSpace::Scene, |sp| sp.0);
    let scene_panels = edit_visible && active_space == StudioSpace::Scene;
    for (bar, tree, inspector, resources, shell, spacer, mut node) in &mut chrome_nodes {
        let display = if let Some(bar) = bar {
            if bar.0 == (playing && !s.confirm_close) {
                Display::Flex
            } else {
                Display::None
            }
        } else if let Some(shell) = shell {
            if edit_visible && active_space == shell.0 {
                Display::Flex
            } else {
                Display::None
            }
        } else if spacer.is_some() {
            if scene_panels {
                Display::Flex
            } else {
                Display::None
            }
        } else {
            continue;
        };
        let display =
            if !scene_panels && (tree.is_some() || inspector.is_some() || resources.is_some()) {
                Display::None
            } else {
                display
            };
        if node.display != display {
            node.display = display;
        }
    }
    if playing && !s.confirm_close {
        return;
    }
    for (kind, mut label) in &mut labels {
        let value = match kind {
            Label::Scene => format!("{}{}", identity.scene_name, suffix),
            // TASK-818: the inspector line is Studio-domain
            // text (identity, axes, rotation/scale, draw order,
            // texture/anchor/visibility, edit buffer).
            Label::Inspector => s.inspector_text(),
            Label::Status => s.status.chars().take(105).collect(),
        };
        if label.0 != value {
            label.0 = value;
        }
    }
    // TASK-818 tree/resources: rebuild rows only when the
    // signature (scene + ids/names/visibility in order) changes
    // — a drag, nudge or typed commit never rebuilds (AC5).
    let entities: Vec<(String, String, bool, String)> = s.json["entities"]
        .as_array()
        .map(|es| {
            es.iter()
                .map(|e| {
                    let id = e["id"].as_str().unwrap_or_default().to_owned();
                    let name = e["name"].as_str().unwrap_or(&id).to_owned();
                    let asset = e["components"]
                        .as_array()
                        .and_then(|cs| {
                            cs.iter()
                                .find(|c| c["type_id"] == "editor.Sprite2D")
                                .and_then(|c| c.pointer("/values/asset"))
                                .and_then(|v| v.as_str())
                        })
                        .map(|a| a.rsplit('/').next().unwrap_or(a).to_owned())
                        .filter(|a| !a.is_empty())
                        .unwrap_or_else(|| id.clone());
                    (id, name, envelope_visible(e), asset)
                })
                .collect()
        })
        .unwrap_or_default();
    let signature = entities.iter().fold(
        format!("{}|", s.scene_path.display()),
        |acc, (id, name, visible, _)| format!("{acc}{id}:{name}:{visible};"),
    );
    if signature != tree_state.signature {
        tree_state.signature = signature;
        let stale: Vec<Entity> = rows
            .iter()
            .filter(|(_, tree, res, _, _)| tree.is_some() || res.is_some())
            .map(|(e, _, _, _, _)| e)
            .collect();
        for entity in stale {
            commands.entity(entity).despawn();
        }
        if let Ok(panel) = tree_panel.single() {
            for (id, name, visible, _) in &entities {
                let child = commands.spawn(tree_row(id, name, *visible)).id();
                commands.entity(panel).add_child(child);
            }
        }
        if let Ok(panel) = res_panel.single() {
            for (id, _, _, asset) in &entities {
                let child = commands.spawn(resource_button(id, asset)).id();
                commands.entity(panel).add_child(child);
            }
        }
    }
    // Selection highlight (UI-S02/S04): the same stable id is
    // lit in tree, resources and inspector at once. Runs every
    // frame but only writes the color when it changes.
    let selected_id = s.selected_id();
    for (_, tree, res, hover, mut color) in &mut rows {
        let (id, is_resource) = match (tree, res) {
            (Some(row), _) => (row.0.as_str(), false),
            (None, Some(row)) => (row.0.as_str(), true),
            (None, None) => continue,
        };
        let tint = if is_resource && hover.is_some_and(|h| h.0) {
            Color::srgb(0.18, 0.42, 0.55)
        } else if selected_id.as_deref() == Some(id) {
            TEAL
        } else {
            BUTTON
        };
        if color.0 != tint {
            color.0 = tint;
        }
    }
}

// ─── TASK-819 (E1-03/B02 R07) space-switching tests ─────────
// Dispatch-level (headless twin) evidence for the visual
// structure: digit keys and tab clicks switch the local
// `ActiveSpace`, panels/shells follow in `refresh`, selection
// survives the round-trip, and inactive states (Playing)
// receive no digit/tab. Live-window gestures stay NOT_RUN
// until the Xvfb pass; nothing here claims otherwise.
#[cfg(test)]
mod space_tests {
    use super::*;
    use bevy::input::{ButtonState, InputPlugin, keyboard::KeyboardInput, mouse::MouseButtonInput};
    use bevy::window::WindowFocused;
    use serde_json::json;
    use std::fs;

    #[test]
    fn digit_keys_map_to_the_four_spaces() {
        assert_eq!(
            StudioSpace::from_digit(KeyCode::Digit1),
            Some(StudioSpace::Scene)
        );
        assert_eq!(
            StudioSpace::from_digit(KeyCode::Digit2),
            Some(StudioSpace::SpriteAtlas)
        );
        assert_eq!(
            StudioSpace::from_digit(KeyCode::Digit3),
            Some(StudioSpace::Animation)
        );
        assert_eq!(
            StudioSpace::from_digit(KeyCode::Digit4),
            Some(StudioSpace::Rigging)
        );
        assert_eq!(StudioSpace::from_digit(KeyCode::Digit5), None);
        assert_eq!(StudioSpace::from_digit(KeyCode::KeyA), None);
        assert_eq!(ActiveSpace::default().0, StudioSpace::Scene);
    }

    fn space_scratch() -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mcode-819-space-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("room.scene.json");
        let actor = |id: &str, name: &str, x: f64, y: f64| {
            json!({"id": id, "name": name, "components": [
                {"type_id": "editor.Transform2D", "values": {"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}, "anchor": "Center"}},
            ]})
        };
        let scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [actor("p", "Player", 0.0, 0.0), actor("d", "Decoy", 100.0, 50.0)]
        });
        fs::write(&path, scene.to_string()).unwrap();
        (dir, path)
    }

    /// Minimal twin: only the studio UI systems, on the same
    /// resources the gated plugin would register.
    fn space_app(scene_path: &std::path::Path) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(InputPlugin);
        app.add_message::<WindowFocused>();
        app.add_message::<bevy::window::WindowCloseRequested>();
        app.add_message::<bevy::window::FileDragAndDrop>();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<frame_rate::WindowRate>();
        app.init_resource::<PlayerWindowState>();
        app.init_resource::<MatchState>();
        app.insert_resource(PlayMode::Edit);
        let dir = scene_path.parent().unwrap().to_path_buf();
        app.insert_resource(super::super::super::resolve_identity(
            scene_path,
            Some(&dir),
            "Room",
            "main",
        ));
        app.insert_resource(Studio::read(scene_path).unwrap());
        app.add_systems(Startup, setup);
        app.add_systems(Update, (input, super::super::apply, refresh).chain());
        app
    }

    fn tap_key(app: &mut App, key: KeyCode) {
        let event = |state| KeyboardInput {
            key_code: key,
            logical_key: bevy::input::keyboard::Key::Character(" ".into()),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut().write_message(event(ButtonState::Pressed));
        app.update();
        app.world_mut().write_message(event(ButtonState::Released));
    }

    fn click_entity(app: &mut App, entity: Entity) {
        app.world_mut().entity_mut(entity).insert(Hovered(true));
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: Entity::PLACEHOLDER,
        });
        app.world_mut().entity_mut(entity).insert(Hovered(false));
    }

    fn active(app: &App) -> StudioSpace {
        app.world().resource::<ActiveSpace>().0
    }

    fn display_of<T: bevy::ecs::component::Component>(app: &mut App) -> Display {
        let world = app.world_mut();
        let mut query = world.query::<(&T, &Node)>();
        query.iter(world).next().unwrap().1.display
    }

    fn shell_display(app: &mut App, space: StudioSpace) -> Display {
        let world = app.world_mut();
        let mut query = world.query::<(&SpaceShell, &Node)>();
        query
            .iter(world)
            .find(|(shell, _)| shell.0 == space)
            .unwrap()
            .1
            .display
    }

    #[test]
    fn digits_and_tabs_switch_space_and_keep_selection() {
        let (dir, path) = space_scratch();
        let mut app = space_app(&path);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        // Structure: 5 chrome / 3 labels (asserted counts the
        // B02 suite pins), 4 tabs, 3 hidden shells, and every
        // edit-chrome region in-flow (never Absolute).
        {
            let world = app.world_mut();
            assert_eq!(world.query::<&Chrome>().iter(world).count(), 5);
            assert_eq!(world.query::<&Label>().iter(world).count(), 3);
            assert_eq!(world.query::<&SpaceTab>().iter(world).count(), 4);
            assert_eq!(world.query::<&SpaceShell>().iter(world).count(), 3);
            let mut chrome = world.query::<(&Chrome, &Node)>();
            assert!(
                chrome
                    .iter(world)
                    .filter(|(bar, _)| !bar.0)
                    .all(|(_, node)| node.position_type != PositionType::Absolute),
                "edit chrome must be in-flow so panels cannot cover bars"
            );
        }
        assert_eq!(display_of::<TreePanel>(&mut app), Display::Flex);
        assert_eq!(
            shell_display(&mut app, StudioSpace::SpriteAtlas),
            Display::None
        );
        // Select entity "p" through its tree row button.
        let select_p = {
            let world = app.world_mut();
            let mut query = world.query::<(&Tool, Entity)>();
            query
                .iter(world)
                .find(|(tool, _)| matches!(&tool.0, Action::Select(id) if id == "p"))
                .unwrap()
                .1
        };
        click_entity(&mut app, select_p);
        assert_eq!(
            app.world().resource::<Studio>().selected_id(),
            Some("p".to_owned())
        );
        // Digit2: Sprite y Atlas shell takes the centre, the
        // Escena panels hide, selection and counts survive.
        tap_key(&mut app, KeyCode::Digit2);
        app.update();
        assert_eq!(active(&app), StudioSpace::SpriteAtlas);
        assert_eq!(
            shell_display(&mut app, StudioSpace::SpriteAtlas),
            Display::Flex
        );
        assert_eq!(display_of::<TreePanel>(&mut app), Display::None);
        assert_eq!(display_of::<InspectorPanel>(&mut app), Display::None);
        assert_eq!(display_of::<ResPanel>(&mut app), Display::None);
        assert_eq!(
            app.world().resource::<Studio>().selected_id(),
            Some("p".to_owned()),
            "switching space must not move the selection"
        );
        // Digit4, then a click on the Animation tab.
        tap_key(&mut app, KeyCode::Digit4);
        app.update();
        assert_eq!(active(&app), StudioSpace::Rigging);
        assert_eq!(shell_display(&mut app, StudioSpace::Rigging), Display::Flex);
        assert_eq!(
            shell_display(&mut app, StudioSpace::SpriteAtlas),
            Display::None
        );
        let anim_tab = {
            let world = app.world_mut();
            let mut query = world.query::<(&SpaceTab, Entity)>();
            query
                .iter(world)
                .find(|(tab, _)| tab.0 == StudioSpace::Animation)
                .unwrap()
                .1
        };
        click_entity(&mut app, anim_tab);
        app.update();
        assert_eq!(active(&app), StudioSpace::Animation);
        // Digit1 returns to Escena with everything restored.
        tap_key(&mut app, KeyCode::Digit1);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        assert_eq!(display_of::<TreePanel>(&mut app), Display::Flex);
        assert_eq!(display_of::<InspectorPanel>(&mut app), Display::Flex);
        assert_eq!(
            shell_display(&mut app, StudioSpace::Animation),
            Display::None
        );
        assert_eq!(
            app.world().resource::<Studio>().selected_id(),
            Some("p".to_owned())
        );
        // Negative (B02): while Playing, digits and tabs are
        // inactive and the space does not move.
        app.world_mut().insert_resource(PlayMode::Playing);
        tap_key(&mut app, KeyCode::Digit3);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        click_entity(&mut app, anim_tab);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        let _ = fs::remove_dir_all(&dir);
    }
}

// ─── TASK-817 (UI-C04 R07) default-font glyph tests ──────────
// Headless twin for the □ failure: Bevy's embedded default
// font is an ASCII subset, so any non-ASCII Studio text
// («Animación», «Rot 0°») shaped to .notdef. These tests pin
// (a) that `setup` installs the vendored DejaVu Sans at the
// default font handle and (b) that the embedded face's cmap
// maps every glyph class the current window texts use.
// The live-window pass still owns the final visual verdict.
#[cfg(test)]
mod font_tests {
    use super::*;

    fn be16(bytes: &[u8], off: usize) -> u16 {
        u16::from_be_bytes([bytes[off], bytes[off + 1]])
    }
    fn be32(bytes: &[u8], off: usize) -> u32 {
        u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    }

    /// Glyph id for `cp` from the first Unicode cmap subtable
    /// (format 12 preferred, then format 4); 0 is .notdef.
    fn glyph_for(bytes: &[u8], cp: u32) -> u32 {
        let num_tables = be16(bytes, 4) as usize;
        let mut cmap_off = 0usize;
        for i in 0..num_tables {
            let rec = 12 + i * 16;
            if &bytes[rec..rec + 4] == b"cmap" {
                cmap_off = be32(bytes, rec + 8) as usize;
            }
        }
        assert!(cmap_off > 0, "font has no cmap table");
        let n_sub = be16(bytes, cmap_off + 2) as usize;
        let mut chosen: Option<(u16, usize)> = None;
        for i in 0..n_sub {
            let sub_off = cmap_off + be32(bytes, cmap_off + 8 + i * 8) as usize;
            let fmt = be16(bytes, sub_off);
            if fmt == 12 || (fmt == 4 && chosen.is_none()) {
                chosen = Some((fmt, sub_off));
                if fmt == 12 {
                    break;
                }
            }
        }
        let (fmt, base) = chosen.expect("no cmap format 4/12 subtable");
        if fmt == 12 {
            let n_groups = be32(bytes, base + 12) as usize;
            let (mut lo, mut hi) = (0usize, n_groups);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let g = base + 16 + mid * 12;
                let (start, end, first_glyph) =
                    (be32(bytes, g), be32(bytes, g + 4), be32(bytes, g + 8));
                if cp < start {
                    hi = mid;
                } else if cp > end {
                    lo = mid + 1;
                } else {
                    return first_glyph + (cp - start);
                }
            }
            return 0;
        }
        // Format 4 (BMP only).
        if cp > 0xFFFF {
            return 0;
        }
        let seg_count = (be16(bytes, base + 6) / 2) as usize;
        let end_off = base + 14;
        let start_off = end_off + seg_count * 2 + 2;
        let delta_off = start_off + seg_count * 2;
        let range_off = delta_off + seg_count * 2;
        for i in 0..seg_count {
            let end_code = be16(bytes, end_off + i * 2) as u32;
            if cp > end_code {
                continue;
            }
            let start_code = be16(bytes, start_off + i * 2) as u32;
            if cp < start_code {
                return 0;
            }
            let delta =
                i16::from_be_bytes([bytes[delta_off + i * 2], bytes[delta_off + i * 2 + 1]]) as i32;
            let range_delta = be16(bytes, range_off + i * 2) as usize;
            if range_delta == 0 {
                return ((cp as i32 + delta) & 0xFFFF) as u32;
            }
            let glyph_index_off = range_off + i * 2 + range_delta + (cp - start_code) as usize * 2;
            let gid = be16(bytes, glyph_index_off) as i32;
            return if gid == 0 {
                0
            } else {
                ((gid + delta) & 0xFFFF) as u32
            };
        }
        0
    }

    #[test]
    fn embedded_default_font_covers_current_window_glyphs() {
        let bytes: &[u8] = include_bytes!("../../../assets/fonts/DejaVuSans.ttf");
        assert_eq!(
            &bytes[..4],
            &[0x00, 0x01, 0x00, 0x00],
            "vendored font is TTF"
        );
        assert!(bytes.len() > 100_000, "full face, not the ASCII subset");
        // Every character class the live window showed as □
        // (tab «Animación», inspector «Rot 0° / 0.63×0.63»,
        // status «— · → ±») plus Spanish data («Raíces»).
        for ch in "ó°×·—–→±íáéúñüÁ…".chars() {
            assert_ne!(
                glyph_for(bytes, ch as u32),
                0,
                "embedded font misses {ch:?} (U+{:04X})",
                ch as u32
            );
        }
        for sample in [
            "Animación",
            "Rot 0°",
            "0.63×0.63",
            "Raíces",
            "Sin clip vinculado",
            "F2 save & open · F3 discard & open · F4 cancel",
        ] {
            for ch in sample.chars() {
                assert_ne!(
                    glyph_for(bytes, ch as u32),
                    0,
                    "misses {ch:?} in {sample:?}"
                );
            }
        }
    }

    #[test]
    fn setup_installs_vendored_font_at_default_handle() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<Assets<bevy::text::Font>>();
        app.add_systems(Startup, setup);
        app.update();
        let fonts = app.world().resource::<Assets<bevy::text::Font>>();
        let installed = fonts
            .get(bevy::asset::AssetId::<bevy::text::Font>::default())
            .expect("setup must install a font at the default handle");
        assert_eq!(
            installed.data.len(),
            include_bytes!("../../../assets/fonts/DejaVuSans.ttf").len(),
            "default handle must hold the vendored DejaVu face"
        );
    }
}

// ─── TASK-815 (UI-S12 ventana) open-source round-trip tests ──
// Headless-twin evidence for the inspector wiring: the button
// exists with a selection, opening resolves through the B05
// service (`open_source_from_use`) and navigates to Sprite y
// Atlas with a return snapshot, and coming back (button or
// digit 1) recovers selection and position. Negatives (no
// selection, unopenable use, dangling reference) set only the
// status line — no navigation, no mutation. The live Xvfb
// pass owns the final visual verdict.
#[cfg(test)]
mod source_from_use_tests {
    use super::*;
    use bevy::input::{ButtonState, InputPlugin, keyboard::KeyboardInput, mouse::MouseButtonInput};
    use bevy::window::WindowFocused;
    use serde_json::json;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn source_scratch(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mcode-815ui-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("scenes")).unwrap();
        fs::create_dir_all(dir.join("resources")).unwrap();
        let project = json!({
            "version": "0.1", "name": "room-proj", "scenes": ["room"],
            "active_scene": "room",
            "scene_assets": [
                {"asset_id": "id_stanley", "logical_path": "stanley.png", "role": "actor", "current_version": 1, "tags": [], "created_at": 0, "updated_at": 0},
                {"asset_id": "id_atlas", "logical_path": "movimiento.png", "role": "actor", "current_version": 1, "tags": [], "created_at": 0, "updated_at": 0}
            ],
            "worlds": [], "active_world": null
        });
        fs::write(dir.join("project.json"), project.to_string()).unwrap();
        let transform = |x: f64, y: f64| json!({"type_id": "editor.Transform2D", "values": {"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}});
        let scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "animation_clips": [
                {"atlas": "movimiento.png", "frame_duration_ms": 50, "frames": [{"h": 128, "w": 160, "x": 0, "y": 384}], "loop": true, "name": "Correr"}
            ],
            "entities": [
                {"id": "player", "name": "Stanley", "components": [
                    {"type_id": "editor.ScriptRef", "values": {"path": "scripts/ai.json"}},
                    transform(-270.0, -116.0),
                    {"type_id": "editor.Sprite2D", "values": {"asset": "stanley.png", "clip": "Correr", "anchor": "Center"}},
                    {"type_id": "editor.Visible", "values": {"visible": true}},
                    {"type_id": "game.PlayerController", "values": {"speed": 180}}
                ]},
                {"id": "bare", "name": "Bare", "components": [
                    transform(10.0, 20.0),
                    {"type_id": "editor.Visible", "values": {"visible": true}}
                ]},
                {"id": "ghost", "name": "Ghost", "components": [
                    transform(30.0, 40.0),
                    {"type_id": "editor.Sprite2D", "values": {"asset": "ghost.png", "anchor": "Center"}}
                ]},
                {"id": "atlasref", "name": "AtlasRef", "components": [
                    transform(50.0, 60.0),
                    {"type_id": "editor.AtlasRef", "values": {"path": "movimiento.png"}}
                ]}
            ]
        });
        let path = dir.join("scenes").join("room.scene.json");
        fs::write(&path, scene.to_string()).unwrap();
        // File-backed sources exist; ghost.png deliberately does not.
        fs::write(dir.join("resources").join("stanley.png"), b"").unwrap();
        fs::write(dir.join("resources").join("movimiento.png"), b"").unwrap();
        (dir, path)
    }

    fn source_app(scene_path: &Path) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(InputPlugin);
        app.add_message::<WindowFocused>();
        app.add_message::<bevy::window::WindowCloseRequested>();
        app.add_message::<bevy::window::FileDragAndDrop>();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<frame_rate::WindowRate>();
        app.init_resource::<PlayerWindowState>();
        app.init_resource::<MatchState>();
        app.insert_resource(PlayMode::Edit);
        let dir = scene_path.parent().unwrap().parent().unwrap().to_path_buf();
        app.insert_resource(super::super::super::resolve_identity(
            scene_path,
            Some(&dir),
            "Room",
            "room",
        ));
        app.insert_resource(Studio::read(scene_path).unwrap());
        app.add_systems(Startup, setup);
        app.add_systems(Update, (input, super::super::apply, refresh).chain());
        app
    }

    fn tap_key(app: &mut App, key: KeyCode) {
        let event = |state| KeyboardInput {
            key_code: key,
            logical_key: bevy::input::keyboard::Key::Character(" ".into()),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut().write_message(event(ButtonState::Pressed));
        app.update();
        app.world_mut().write_message(event(ButtonState::Released));
    }

    fn click_entity(app: &mut App, entity: Entity) {
        app.world_mut().entity_mut(entity).insert(Hovered(true));
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: Entity::PLACEHOLDER,
        });
        app.world_mut().entity_mut(entity).insert(Hovered(false));
    }

    fn button_entity<T: bevy::ecs::component::Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut query = world.query::<(&T, Entity)>();
        query.iter(world).next().expect("button present").1
    }

    fn select_by_tree(app: &mut App, id: &str) {
        let row = {
            let world = app.world_mut();
            let mut query = world.query::<(&Tool, Entity)>();
            query
                .iter(world)
                .find(|(tool, _)| matches!(&tool.0, Action::Select(selected) if selected == id))
                .unwrap_or_else(|| panic!("tree row for {id}"))
                .1
        };
        click_entity(app, row);
        app.update();
    }

    fn active(app: &App) -> StudioSpace {
        app.world().resource::<ActiveSpace>().0
    }

    fn pending(app: &App) -> Option<SourceReturnSnapshot> {
        app.world().resource::<SourceReturn>().pending.clone()
    }

    #[test]
    fn open_button_present_navigates_and_back_restores_player() {
        let (dir, path) = source_scratch("roundtrip");
        let mut app = source_app(&path);
        app.update();
        // Button present with the auto-selected player; inspector
        // visible in Escena. Opening wrote nothing to the document.
        let bytes_before = app.world().resource::<Studio>().doc.canonical_bytes();
        assert_eq!(
            app.world().resource::<Studio>().selected_id(),
            Some("player".to_owned())
        );
        let open_button = button_entity::<OpenSourceFromUseButton>(&mut app);
        let back_button = button_entity::<BackToSceneButton>(&mut app);
        // Open from Stanley's use: decoy script loses, sprite wins,
        // space becomes Sprite y Atlas with a return snapshot.
        click_entity(&mut app, open_button);
        app.update();
        assert_eq!(active(&app), StudioSpace::SpriteAtlas);
        let snapshot = pending(&app).expect("return snapshot pending");
        assert_eq!(snapshot.entity_id, "player");
        assert_eq!(snapshot.entity_name, "Stanley");
        assert_eq!(snapshot.position, Some((-270.0, -116.0)));
        assert_eq!(snapshot.asset_path, "stanley.png");
        assert_eq!(
            snapshot.space,
            editor_application::reimport::SourceSpace::Sprite
        );
        assert_eq!(
            app.world().resource::<Studio>().selected_id(),
            Some("player".to_owned())
        );
        assert!(
            app.world()
                .resource::<Studio>()
                .status
                .contains("stanley.png"),
            "{:?}",
            app.world().resource::<Studio>().status
        );
        // Back restores player and position; document untouched.
        click_entity(&mut app, back_button);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        assert!(pending(&app).is_none());
        let studio = app.world().resource::<Studio>();
        assert_eq!(studio.selected_id(), Some("player".to_owned()));
        assert_eq!(
            studio.position_of("player"),
            Some(Vec2::new(-270., -116.)),
            "player position recovered"
        );
        assert!(studio.status.contains("recuperado"), "{}", studio.status);
        assert_eq!(studio.doc.canonical_bytes(), bytes_before);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keyboard_open_and_digit_return_restore() {
        let (dir, path) = source_scratch("keyboard");
        let mut app = source_app(&path);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        tap_key(&mut app, KeyCode::KeyO);
        app.update();
        assert_eq!(active(&app), StudioSpace::SpriteAtlas);
        assert!(pending(&app).is_some());
        tap_key(&mut app, KeyCode::Digit1);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        assert!(pending(&app).is_none());
        let studio = app.world().resource::<Studio>();
        assert_eq!(studio.selected_id(), Some("player".to_owned()));
        assert_eq!(studio.position_of("player"), Some(Vec2::new(-270., -116.)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn negatives_never_navigate_or_mutate() {
        let (dir, path) = source_scratch("negatives");
        let mut app = source_app(&path);
        app.update();
        let (json_before, revision_before) = {
            let studio = app.world().resource::<Studio>();
            (studio.json.clone(), studio.revision.clone())
        };
        // Unopenable use (bare entity: no asset reference).
        select_by_tree(&mut app, "bare");
        let open_button = button_entity::<OpenSourceFromUseButton>(&mut app);
        click_entity(&mut app, open_button);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        assert!(pending(&app).is_none());
        assert!(
            app.world()
                .resource::<Studio>()
                .status
                .contains("no tiene una referencia abrible"),
            "{}",
            app.world().resource::<Studio>().status
        );
        // Dangling reference: named diagnostic, nothing changes.
        select_by_tree(&mut app, "ghost");
        let open_button = button_entity::<OpenSourceFromUseButton>(&mut app);
        click_entity(&mut app, open_button);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        assert!(pending(&app).is_none());
        let studio = app.world().resource::<Studio>();
        assert!(
            studio.status.contains("Referencia colgante"),
            "{}",
            studio.status
        );
        assert!(studio.status.contains("ghost.png"), "{}", studio.status);
        assert_eq!(studio.json, json_before);
        assert_eq!(studio.revision, revision_before);
        assert_eq!(studio.selected_id(), Some("ghost".to_owned()));
        let _ = fs::remove_dir_all(&dir);

        // No selection at all (empty scene): readable message only.
        let empty_dir =
            std::env::temp_dir().join(format!("mcode-815ui-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&empty_dir);
        fs::create_dir_all(empty_dir.join("scenes")).unwrap();
        fs::write(
            empty_dir.join("project.json"),
            json!({"version": "0.1", "name": "empty", "scenes": ["empty"], "active_scene": "empty", "scene_assets": [], "worlds": [], "active_world": null}).to_string(),
        )
        .unwrap();
        let empty_path = empty_dir.join("scenes").join("empty.scene.json");
        fs::write(
            &empty_path,
            json!({"version": "0.1", "scene_id": "empty", "name": "Empty", "entities": []})
                .to_string(),
        )
        .unwrap();
        let mut app = source_app(&empty_path);
        app.update();
        assert!(app.world().resource::<Studio>().selected_id().is_none());
        let open_button = button_entity::<OpenSourceFromUseButton>(&mut app);
        click_entity(&mut app, open_button);
        app.update();
        assert_eq!(active(&app), StudioSpace::Scene);
        assert!(pending(&app).is_none());
        assert!(
            app.world()
                .resource::<Studio>()
                .status
                .contains("Sin selección"),
            "{}",
            app.world().resource::<Studio>().status
        );
        let _ = fs::remove_dir_all(&empty_dir);
    }

    #[test]
    fn atlas_only_reference_opens_atlas_source_space() {
        let (dir, path) = source_scratch("atlas");
        let mut app = source_app(&path);
        app.update();
        select_by_tree(&mut app, "atlasref");
        let open_button = button_entity::<OpenSourceFromUseButton>(&mut app);
        click_entity(&mut app, open_button);
        app.update();
        assert_eq!(active(&app), StudioSpace::SpriteAtlas);
        let snapshot = pending(&app).expect("return snapshot pending");
        assert_eq!(snapshot.entity_id, "atlasref");
        assert_eq!(snapshot.asset_path, "movimiento.png");
        assert_eq!(
            snapshot.space,
            editor_application::reimport::SourceSpace::Atlas
        );
        assert_eq!(snapshot.position, Some((50.0, 60.0)));
        let _ = fs::remove_dir_all(&dir);
    }
}

// ─── TASK-818 (UI-C08/C09/C10) live-camera tests ────────────
// Headless twins for the camera gestures the live pass found
// dead: wheel zoom (was: no handler at all), middle-button
// hand pan (was: central drag without effect), and the manual
// view across a restart (was: fit after relaunch). Pointer
// injection here is message-level (MouseWheel / MouseButtonInput
// / cursor position), the same surface the live Xvfb pass
// drives; the pure anchor/delta/sidecar math is pinned in
// room_camera's own tests.
#[cfg(test)]
mod camera_tests {
    use super::*;
    use bevy::input::{
        ButtonState, InputPlugin,
        mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel},
        touch::TouchPhase,
    };
    use bevy::window::WindowFocused;
    use serde_json::json;
    use std::fs;
    use std::path::{Path, PathBuf};

    type View = super::super::super::room_camera::EditorViewState;

    fn cam_scratch(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mcode-818cam-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let scenes = dir.join("scenes");
        fs::create_dir_all(&scenes).unwrap();
        let actor = |id: &str, name: &str, x: f64, y: f64| {
            json!({"id": id, "name": name, "components": [
                {"type_id": "editor.Transform2D", "values": {"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}, "anchor": "Center"}},
            ]})
        };
        let scene = |id: &str, name: &str| {
            json!({
                "version": "0.1", "scene_id": id, "name": name,
                "entities": [actor("p", "Player", -270.0, -116.0), actor("d", "Decoy", 100.0, 50.0)]
            })
            .to_string()
        };
        let muelle = scenes.join("muelle.scene.json");
        let plaza = scenes.join("plaza.scene.json");
        fs::write(&muelle, scene("muelle", "Muelle")).unwrap();
        fs::write(&plaza, scene("plaza", "Plaza")).unwrap();
        (dir, muelle, plaza)
    }

    /// Minimal twin with the editorial view registered and a
    /// primary window (cursor at 200,200) plus a Camera2d at
    /// 0.5 world units per pixel — the surfaces `input` reads.
    fn cam_app(project: &Path, scene_path: &Path) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(InputPlugin);
        app.add_message::<WindowFocused>();
        app.add_message::<bevy::window::WindowCloseRequested>();
        app.add_message::<bevy::window::FileDragAndDrop>();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<frame_rate::WindowRate>();
        app.init_resource::<PlayerWindowState>();
        app.init_resource::<MatchState>();
        app.init_resource::<View>();
        app.insert_resource(PlayMode::Edit);
        app.insert_resource(super::super::super::resolve_identity(
            scene_path,
            Some(project),
            "Room",
            "main",
        ));
        app.insert_resource(Studio::read(scene_path).unwrap());
        app.add_systems(Startup, setup);
        app.add_systems(Update, (input, super::super::apply, refresh).chain());
        let mut window = Window::default();
        window.set_cursor_position(Some(Vec2::new(200.0, 200.0)));
        app.world_mut().spawn((window, PrimaryWindow));
        app.world_mut().spawn((
            Camera2d,
            Projection::Orthographic(OrthographicProjection {
                scale: 0.5,
                ..OrthographicProjection::default_2d()
            }),
            Transform::default(),
            GlobalTransform::default(),
        ));
        app
    }

    fn view(app: &App) -> View {
        app.world().resource::<View>().clone()
    }

    fn wheel(app: &mut App, lines: f32) {
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: lines,
            window: Entity::PLACEHOLDER,
            phase: TouchPhase::Moved,
        });
        app.update();
    }

    fn set_cursor(app: &mut App, pos: Vec2) {
        let world = app.world_mut();
        let mut query = world.query::<&mut Window>();
        query
            .single_mut(world)
            .expect("one primary window")
            .set_cursor_position(Some(pos));
    }

    fn button(app: &mut App, state: ButtonState) {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Middle,
            state,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }

    #[test]
    fn wheel_zooms_within_limits_without_touching_the_document() {
        let (project, scene, _) = cam_scratch("wheel");
        let mut app = cam_app(&project, &scene);
        app.update();
        wheel(&mut app, 1.0);
        let v = view(&app);
        assert_eq!(v.zoom, 1.25, "one notch is the keyboard step");
        assert!(v.manual);
        assert!(
            !app.world().resource::<Studio>().dirty,
            "wheel zoom must not dirty the document"
        );
        // Saturates at the UI-C10 ceilings, both directions
        // (each event's line count clamps to ±10, so repeat).
        wheel(&mut app, 40.0);
        assert_eq!(view(&app).zoom, 8.0);
        for _ in 0..3 {
            wheel(&mut app, -80.0);
        }
        assert_eq!(view(&app).zoom, 0.25);
        assert!(!app.world().resource::<Studio>().dirty);
    }

    #[test]
    fn middle_drag_pans_without_touching_the_document() {
        let (project, scene, _) = cam_scratch("pan");
        let mut app = cam_app(&project, &scene);
        app.update();
        // Press at (200,200): anchor only — a bare middle
        // click must not seize the manual view.
        button(&mut app, ButtonState::Pressed);
        assert!(!view(&app).manual, "anchor frame must not pan");
        // Drag to (260,180) at 0.5 world/px: the drawing
        // follows the cursor, centre moves (-30,-10).
        set_cursor(&mut app, Vec2::new(260.0, 180.0));
        app.update();
        let v = view(&app);
        assert_eq!(v.pan, Vec2::new(-30.0, -10.0));
        assert!(v.manual);
        assert!(
            !app.world().resource::<Studio>().dirty,
            "pan must not dirty the document"
        );
        // Release ends the pan; the view stays where it landed.
        button(&mut app, ButtonState::Released);
        set_cursor(&mut app, Vec2::new(400.0, 400.0));
        app.update();
        assert_eq!(view(&app).pan, Vec2::new(-30.0, -10.0));
    }

    #[test]
    fn manual_view_survives_a_restart_via_the_project_sidecar() {
        let (project, scene, plaza) = cam_scratch("persist");
        let scene_before = fs::read(&scene).unwrap();
        {
            let mut app = cam_app(&project, &scene);
            app.update(); // prime the sidecar poll snapshot
            {
                let mut v = app.world_mut().resource_mut::<View>();
                v.pan = Vec2::new(10.0, -5.0);
                v.zoom = 2.5;
                v.manual = true;
                v.grid = true;
            }
            app.update(); // poll persists the changed view
            assert!(
                project.join(".bevy-studio-view.json").exists(),
                "sidecar must exist after a manual view change"
            );
        }
        // Simulated restart: fresh app, same project on disk.
        let mut app = cam_app(&project, &scene);
        app.update();
        let v = view(&app);
        assert_eq!(v.pan, Vec2::new(10.0, -5.0));
        assert_eq!(v.zoom, 2.5);
        assert!(v.manual && v.grid);
        assert_eq!(
            fs::read(&scene).unwrap(),
            scene_before,
            "the scene JSON itself is never rewritten by view persistence"
        );
        // A scene with no entry still opens on the auto-fit.
        let mut fresh = cam_app(&project, &plaza);
        fresh.update();
        let v = view(&fresh);
        assert!(!v.manual && v.zoom == 1.0 && v.pan == Vec2::ZERO);
    }
}
