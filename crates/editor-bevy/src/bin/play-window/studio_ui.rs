use super::*;
use bevy::ecs::system::SystemParam;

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

fn bar(y: Val, bottom: Val) -> Node {
    Node {
        position_type: PositionType::Absolute,
        top: y,
        bottom,
        width: percent(100),
        padding: UiRect::axes(px(15), px(10)),
        column_gap: px(9),
        row_gap: px(6),
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        ..default()
    }
}
pub(super) fn setup(mut commands: Commands) {
    commands.spawn((
        Chrome(false),
        Hovered::default(),
        Pickable::default(),
        bar(px(0), Val::Auto),
        BackgroundColor(PANEL),
        children![
            text("BEVY  /  2D", 16., HINT),
            button("Play   F5", Action::Toggle),
            button("Save", Action::Save),
            button("Undo", Action::Undo),
            button("Redo", Action::Redo),
            button("Reload", Action::Reload),
            button("Build   F9", Action::Build),
            button("Recent", Action::OpenMostRecent),
            button("Recover draft", Action::RecoverDraft),
            button("Discard draft", Action::DiscardDraft),
            button("Help   F1", Action::ToggleHelp),
            button("Keep tweak   F7", Action::ApplyChosenDelta),
            button("Discard tweaks", Action::DiscardDeltas),
            button("Prev", Action::Scene(-1)),
            button("Next", Action::Scene(1)),
            (Label::Scene, text("", 15., INK)),
        ],
    ));
    commands.spawn((
        Chrome(false),
        Hovered::default(),
        Pickable::default(),
        bar(Val::Auto, px(0)),
        BackgroundColor(PANEL),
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
            (Label::Inspector, text("", 15., INK)),
            text("Move: arrows   Shift: 10 px", 13., HINT),
            (Label::Status, text("", 13., HINT))
        ],
    ));
    // TASK-818: hierarchy (left) and scene resources (bottom)
    // panels. Their rows are spawned by `refresh` from the
    // active document; the panels themselves are static chrome
    // (edit-only, like the bars) and pickable, so a press on
    // panel background blocks the canvas pick behind it (AC4).
    commands.spawn((
        Chrome(false),
        TreePanel,
        Hovered::default(),
        Pickable::default(),
        Node {
            position_type: PositionType::Absolute,
            top: px(64),
            left: px(8),
            width: px(204),
            padding: UiRect::axes(px(8), px(8)),
            row_gap: px(4),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        BackgroundColor(PANEL),
        children![text("Hierarchy", 13., HINT)],
    ));
    commands.spawn((
        Chrome(false),
        ResPanel,
        Hovered::default(),
        Pickable::default(),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(72),
            left: px(8),
            padding: UiRect::axes(px(8), px(6)),
            column_gap: px(6),
            flex_wrap: FlexWrap::Wrap,
            ..default()
        },
        BackgroundColor(PANEL),
        children![text("Resources", 13., HINT)],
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

#[derive(SystemParam)]
pub(super) struct InputRes<'w> {
    s: ResMut<'w, Studio>,
    mode: Res<'w, PlayMode>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    images: Res<'w, Assets<Image>>,
}

// TASK-818 adds typed-text + panel-hover params (9 total):
// the input arbitration reads/writes them in one pass.
#[allow(clippy::too_many_arguments)]
pub(super) fn input(
    res: InputRes,
    mut close: MessageReader<WindowCloseRequested>,
    mut drops: MessageReader<FileDragAndDrop>,
    mut texts: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut tools: Query<(&Tool, &Hovered, &mut BackgroundColor)>,
    panels: Query<&Hovered, With<Chrome>>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    sprites: Query<(&SceneStableId, &Transform, &Sprite, &Anchor, &Visibility)>,
) {
    let InputRes {
        mut s,
        mode,
        keys,
        mouse,
        images,
    } = res;
    // TASK-818 (UI-C06): typed inspector text accumulates in
    // the field-edit buffer only. Text arriving outside an
    // edit is drained and discarded, so it can never leak into
    // the next edit (or anywhere else).
    if s.field_edit.is_some() {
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
    let mut clicked = None;
    for (tool, hover, mut color) in &mut tools {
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
    // TASK-812: while Playing the edit chrome is inactive —
    // only the Play/Stop toggle (the visible Stop button) may
    // dispatch from a click. Every other tool is dropped here
    // instead of reaching dispatch as a rejected edit.
    // TASK-817: help likewise admits only its own toggle.
    let clicked = clicked.filter(|action| {
        (!help_open || matches!(action, Action::ToggleHelp))
            && (*mode != PlayMode::Playing || matches!(action, Action::Toggle | Action::ToggleHelp))
    });
    let drop = drops.read().find_map(|e| {
        if let FileDragAndDrop::DroppedFile { path_buf, .. } = e {
            Some(path_buf.clone())
        } else {
            None
        }
    });
    let action = if close.read().count() > 0 || key(KeyCode::Escape) || key(KeyCode::KeyQ) {
        Action::Quit
    } else if key(KeyCode::F1) {
        Action::ToggleHelp
    } else if key(KeyCode::F5) {
        Action::Toggle
    } else if let Some(action) = clicked {
        action
    } else if *mode == PlayMode::Playing {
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
                    let (camera, transform) = camera.single().ok()?;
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
            let Ok((camera, transform)) = camera.single() else {
                return;
            };
            let Ok(world_pos) = camera.viewport_to_world_2d(transform, cursor) else {
                return;
            };
            Action::DragTo(world_pos)
        } else {
            return;
        }
    } else if click && !canvas_blocked_by_panel(panel_hovered, s.gesture.is_some()) {
        let Ok(window) = windows.single() else { return };
        let Some(cursor) = window.cursor_position() else {
            return;
        };
        let Ok((camera, transform)) = camera.single() else {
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
        // editorial view instead of moving the entity. The
        // hand/middle-drag gesture itself stays NOT_RUN live
        // (no pointer injection in this environment).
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
    mut bars: Query<(&Chrome, &mut Node)>,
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
    for (bar, mut node) in &mut bars {
        let display = if bar.0 == (playing && !s.confirm_close) {
            Display::Flex
        } else {
            Display::None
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
