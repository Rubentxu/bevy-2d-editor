use super::*;
use bevy::ecs::system::SystemParam;

#[derive(Component)]
pub(super) struct Tool(pub(super) Action);
#[derive(Component)]
pub(super) struct Chrome(pub(super) bool);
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
        Node {
            padding: UiRect::axes(px(12), px(7)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(tint),
        children![text(name, 14., INK)],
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
            button("Prev", Action::Scene(-1)),
            button("Next", Action::Scene(1)),
            (Label::Scene, text("", 15., INK)),
        ],
    ));
    commands.spawn((
        Chrome(false),
        bar(Val::Auto, px(0)),
        BackgroundColor(PANEL),
        children![
            button("Select   Tab", Action::Next),
            (Label::Inspector, text("", 15., INK)),
            text("Move: arrows   Shift: 10 px", 13., HINT),
            (Label::Status, text("", 13., HINT))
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
    sprites: Query<(&SceneStableId, &Transform, &Sprite, &Anchor)>,
    images: Res<Assets<Image>>,
    mut gizmos: Gizmos,
) {
    if *mode != PlayMode::Edit {
        return;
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

pub(super) fn input(
    res: InputRes,
    mut close: MessageReader<WindowCloseRequested>,
    mut drops: MessageReader<FileDragAndDrop>,
    mut tools: Query<(&Tool, &Hovered, &mut BackgroundColor)>,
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
    let ctrl = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    let key = |k| keys.just_pressed(k);
    let click = mouse.just_pressed(MouseButton::Left);
    // History availability (UI-C14): empty directions render dimmed.
    // TASK-817: draft recovery and recents dim the same way
    // when there is nothing to recover/open.
    let (can_undo, can_redo) = (s.can_undo(), s.can_redo());
    let (has_draft, has_recents) = (s.pending_draft.is_some(), !s.recents.is_empty());
    let help_open = s.help;
    let mut clicked = None;
    for (tool, hover, mut color) in &mut tools {
        let tint = if hover.0 {
            Color::srgb(0.18, 0.42, 0.55)
        } else if (matches!(tool.0, Action::Undo) && !can_undo)
            || (matches!(tool.0, Action::Redo) && !can_redo)
            || (matches!(tool.0, Action::RecoverDraft | Action::DiscardDraft) && !has_draft)
            || (matches!(tool.0, Action::OpenMostRecent) && !has_recents)
        {
            Color::srgb(0.08, 0.10, 0.13)
        } else if matches!(tool.0, Action::Toggle) {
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
        Action::Open(file)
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
    } else if click {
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
        Action::Move(
            dir * if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
                10.
            } else {
                1.
            },
        )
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

pub(super) fn refresh(
    res: RefreshRes,
    mut labels: Query<(&Label, &mut Text)>,
    mut bars: Query<(&Chrome, &mut Node)>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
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
            Label::Inspector => {
                let name = s
                    .selected_entity()
                    .and_then(|e| e["name"].as_str())
                    .unwrap_or("None");
                if let Some(p) = s.position() {
                    format!("{name}    X {:.1}   Y {:.1}", p.x, p.y)
                } else if s.selected_entity().is_none() {
                    "Empty room".into()
                } else {
                    name.into()
                }
            }
            Label::Status => s.status.chars().take(105).collect(),
        };
        if label.0 != value {
            label.0 = value;
        }
    }
}
