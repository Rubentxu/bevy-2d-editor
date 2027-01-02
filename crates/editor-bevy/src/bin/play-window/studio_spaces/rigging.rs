//! TASK-824 (Studio E4-01, reapertura R07): contenido del
//! espacio 4 «Rigging» de la ventana nativa.
//!
//! Seleccionar un hueso del guardián (lista del panel o
//! flechas ↑/↓), ajustar su rotación de pose o de clave
//! (botones ±0.01 o flechas ←/→, ×10 con Shift) y leer el
//! resultado evaluado (rotación efectiva + posición mundo)
//! en el propio panel. Cada ajuste es una operación
//! [`RigOp`] ejecutada por el único [`RigService`] y
//! confirmada como una transacción del historial
//! compartido (`Studio::confirm_commands`, el envelope
//! `SetRigStudioState` undoable); la clave `rig_studio`
//! del envelope JSON se resincroniza desde el documento
//! tipado tras cada commit (y tras undo/redo dentro del
//! espacio), de modo que documento tipado, JSON guardado
//! y representación del panel describen el mismo rig.
//! Un rechazo (sin rig, hueso desconocido, conflicto de
//! revisión, cadena sin objetivo IK…) se muestra en el
//! panel y no muta nada: `RigService` trabaja sobre un
//! clon y solo devuelve outcome en éxito.
//!
//! Pendiente declarado (obligaciones UI-R*, ver comentario
//! de evidencia en TASK-824): selección espacial sobre el
//! lienzo con zoom (UI-R02), IK por arrastre con anillo de
//! alcance (UI-R10–R13), overlay Base con líneas (UI-R07,
//! aquí comparación textual), transporte de poses (UI-R15)
//! y coordenadas del clip raster «Correr» de Isla
//! (UI-R03–R06, dependen de E3-01/TASK-822; el lane
//! `animation.rs` ya está integrado en la base fusionada).

use super::super::Studio;
use super::*;
use bevy::ecs::query::QueryFilter;
use bevy::prelude::*;
use editor_application::RigService;
use editor_model::Principal;
use editor_model::ids::StableId;
use editor_model::rig_contract::{RigOp, current_rig_revision};
use editor_model::rig_studio::{RIG_STUDIO_KEY, RigStudioState};

/// Paso de rotación de un clic de botón / pulsación de
/// flecha (radianes). Con Shift las flechas multiplican ×10.
pub(super) const ROT_STEP: f32 = 0.01;
/// Paso de traslación de los botones X/Y (unidades de rig).
pub(super) const TRANS_STEP: f32 = 1.0;

/// Estado local del espacio (nunca viaja al documento):
/// selección de hueso, ámbito editable (pose/clave),
/// comparación Base, último error/aviso legible, huesos
/// ya materializados como filas y última revisión rig
/// resincronizada al envelope JSON.
#[derive(Resource, Default)]
pub(crate) struct RiggingState {
    pub(super) selected: Option<String>,
    pub(super) clave: bool,
    pub(super) base: bool,
    pub(super) error: String,
    pub(super) notice: String,
    pub(super) bones: Vec<String>,
    pub(super) synced_rev: Option<String>,
}

/// Un control del panel. Deliberadamente no es un `Tool`
/// (la `Action` compartida vive en `studio.rs`, lane
/// ajeno): estos botones se recogen en el loop de
/// herramientas de `input` y actúan sobre el documento
/// vía `RigService`, igual que las pestañas de espacio.
#[derive(Component, Clone, Debug)]
pub(crate) enum RigButton {
    /// Fila de hueso: selecciona ese hueso.
    Bone(String),
    /// Gira la selección en pose o en clave (radianes).
    Step(f32),
    /// Traslada la selección (solo ámbito pose).
    Nudge { dx: f32, dy: f32 },
    /// Alterna Pose ↔ Clave (fotograma 01).
    ToggleClave,
    /// Muestra/oculta la posición en reposo en la lectura.
    ToggleBase,
    /// Restaura el punto seleccionado a su base.
    Restore,
    /// Invierte la flexión de la cadena IK de la selección.
    InvertBend,
}

/// Marcador de fila de hueso (para reconstruir la lista
/// solo cuando cambia el conjunto de huesos).
#[derive(Component)]
pub(crate) struct RigBoneRow;

/// Anfitrión de las filas de huesos dentro del shell.
#[derive(Component)]
pub(crate) struct RigPanelHost;

/// Textos vivos del panel actualizados desde el documento.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RigLabel {
    Readout,
    Error,
    Mode,
}

fn rig_button(label: &str, action: RigButton) -> impl Bundle {
    (
        action,
        Hovered::default(),
        Pickable::default(),
        Node {
            padding: UiRect::axes(px(8), px(5)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(BUTTON),
        children![text(label, 13., INK)],
    )
}

fn bone_button(id: &str, label: &str) -> impl Bundle {
    (
        RigButton::Bone(id.to_owned()),
        RigBoneRow,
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

/// Shell del espacio 4: mismo marcador `SpaceShell` y
/// misma geometría que `space_shell` (la visibilidad la
/// sigue gobernando `refresh`), con el panel de rigging
/// como contenido.
pub(super) fn rigging_shell() -> impl Bundle {
    (
        SpaceShell(StudioSpace::Rigging),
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
            text("Rigging", 20., INK),
            text(
                "Guardián — elige un hueso y gira su pose o su clave.",
                13.,
                HINT
            ),
            (
                RigPanelHost,
                Node {
                    width: percent(100),
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(6),
                    row_gap: px(6),
                    ..default()
                },
            ),
            (
                Node {
                    width: percent(100),
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(6),
                    row_gap: px(6),
                    ..default()
                },
                children![
                    rig_button("Rot −0.01", RigButton::Step(-ROT_STEP)),
                    rig_button("Rot +0.01", RigButton::Step(ROT_STEP)),
                    rig_button(
                        "X−",
                        RigButton::Nudge {
                            dx: -TRANS_STEP,
                            dy: 0.0
                        }
                    ),
                    rig_button(
                        "X+",
                        RigButton::Nudge {
                            dx: TRANS_STEP,
                            dy: 0.0
                        }
                    ),
                    rig_button(
                        "Y−",
                        RigButton::Nudge {
                            dx: 0.0,
                            dy: -TRANS_STEP
                        }
                    ),
                    rig_button(
                        "Y+",
                        RigButton::Nudge {
                            dx: 0.0,
                            dy: TRANS_STEP
                        }
                    ),
                    (
                        RigButton::ToggleClave,
                        Hovered::default(),
                        Pickable::default(),
                        Node {
                            padding: UiRect::axes(px(8), px(5)),
                            border_radius: BorderRadius::all(px(5)),
                            ..default()
                        },
                        BackgroundColor(BUTTON),
                        children![(RigLabel::Mode, text("Modo: Pose", 13., INK))],
                    ),
                    rig_button("Base", RigButton::ToggleBase),
                    rig_button("Restaurar punto", RigButton::Restore),
                    rig_button("Invertir flexión", RigButton::InvertBend),
                ],
            ),
            (RigLabel::Readout, text("", 14., INK)),
            (RigLabel::Error, text("", 13., HINT)),
            text(
                "Teclas: ↑/↓ hueso · ←/→ rotación (Shift ×10) · 1 Escena",
                12.,
                HINT
            ),
        ],
    )
}

fn sid(s: &str) -> StableId {
    StableId::new(s.to_owned())
}

/// Bone ids of the selected instance in skeleton order
/// (the compat view when no registry pair resolves).
pub(super) fn bone_ids(state: &RigStudioState) -> Vec<String> {
    match state.selected_pair() {
        Some((def, _)) => def
            .skeleton
            .bones
            .iter()
            .map(|b| b.id.as_str().to_owned())
            .collect(),
        None => state
            .skeleton
            .bones
            .iter()
            .map(|b| b.id.as_str().to_owned())
            .collect(),
    }
}

fn bone_label(state: &RigStudioState, id: &str) -> String {
    let skeleton = match state.selected_pair() {
        Some((def, _)) => &def.skeleton,
        None => &state.skeleton,
    };
    match skeleton.bone(&sid(id)) {
        Some(bone) if !bone.name.is_empty() => format!("{} ({})", bone.name, id),
        _ => id.to_owned(),
    }
}

fn parent_of(state: &RigStudioState, id: &str) -> Option<String> {
    let skeleton = match state.selected_pair() {
        Some((def, _)) => &def.skeleton,
        None => &state.skeleton,
    };
    skeleton
        .bone(&sid(id))
        .and_then(|b| b.parent.as_ref().map(|p| p.as_str().to_owned()))
}

/// Effective local transform (rest + pose override, the
/// field-wise precedence of `Skeleton::effective_local`).
fn effective(state: &RigStudioState, id: &str) -> Option<editor_model::rig::BoneLocalTransform> {
    match state.selected_pair() {
        Some((def, inst)) => def
            .skeleton
            .effective_local(&sid(id), Some(&inst.pose))
            .ok(),
        None => state
            .skeleton
            .effective_local(&sid(id), Some(&state.pose))
            .ok(),
    }
}

/// `(clip activo, valor de la primera clave de rotación)`
/// para el ámbito Clave; `None` si no hay clip/track/clave.
fn clave_actual(state: &RigStudioState, id: &str) -> Option<(String, f32)> {
    let (_, inst) = state.selected_pair()?;
    let clip_name = inst.active_clip.as_ref()?;
    let clip = inst.clips.iter().find(|c| &c.name == clip_name)?;
    let track = clip.tracks.iter().find(|t| t.bone.as_str() == id)?;
    let first = track.rotation.first()?;
    Some((clip_name.clone(), first.rotation_rad))
}

/// Escribe el rig del documento tipado en el envelope
/// JSON (la clave `rig_studio` es un campo de extensión
/// del `SceneDocument`: `rig_studio()` la lee de ahí y
/// Save escribe el envelope). Sin rig, la clave sale.
fn sync_rig_json(s: &mut Studio) {
    let Some(obj) = s.json.as_object_mut() else {
        return;
    };
    match s.doc.rig_studio() {
        Some(state) => {
            if let Ok(value) = serde_json::to_value(&state) {
                obj.insert(RIG_STUDIO_KEY.to_owned(), value);
            }
        }
        None => {
            obj.remove(RIG_STUDIO_KEY);
        }
    }
}

/// Ejecuta una operación rig como UNA transacción del
/// historial compartido: `RigService` valida sobre un
/// clon (rechazo ⇒ documento intacto) y su envelope
/// `SetRigStudioState` se confirma por la vía común de
/// Studio. En éxito resincroniza envelope/dirty/draft.
fn commit(s: &mut Studio, st: &mut RiggingState, op: RigOp, what: String) -> bool {
    let service = RigService::new(Principal::User);
    let outcome = match service.apply_op(&s.doc, current_rig_revision(&s.doc).as_deref(), &op) {
        Ok(outcome) => outcome,
        Err(e) => {
            st.error = format!("rig_error {}: {e}", e.code().as_str());
            s.status = st.error.clone();
            return false;
        }
    };
    match s.confirm_commands(&format!("Rig: {what}"), vec![outcome.envelope.command]) {
        Ok(()) => {
            sync_rig_json(s);
            s.refresh_dirty();
            s.autosave_draft();
            st.error.clear();
            st.notice = format!("{what} aplicado");
            s.status = format!("Rig: {what}");
            println!(
                "studio: rig {what} rev={}",
                current_rig_revision(&s.doc).as_deref().unwrap_or("-")
            );
            true
        }
        Err(e) => {
            st.error = format!("rig_error commit: {e}");
            s.status = st.error.clone();
            false
        }
    }
}

fn require_bone(st: &mut RiggingState) -> Option<String> {
    match &st.selected {
        Some(bone) => Some(bone.clone()),
        None => {
            st.error = "Selecciona un hueso en la lista".to_owned();
            None
        }
    }
}

fn require_state(s: &Studio, st: &mut RiggingState) -> Option<RigStudioState> {
    match s.doc.rig_studio() {
        Some(state) => Some(state),
        None => {
            st.error = "Sin rig en esta escena (rig_error no_rig_state)".to_owned();
            None
        }
    }
}

/// Gira la selección un paso en el ámbito activo.
pub(super) fn step_rotation(s: &mut Studio, st: &mut RiggingState, delta: f32) {
    let Some(bone) = require_bone(st) else { return };
    let Some(state) = require_state(s, st) else {
        return;
    };
    if st.clave {
        let Some((clip, base)) = clave_actual(&state, &bone) else {
            let clip_name = clip_name_of(&state);
            st.error = format!("{bone} sin clave de rotación en el fotograma 01 de {clip_name}");
            return;
        };
        let value = base + delta;
        commit(
            s,
            st,
            RigOp::EditClipRotationKey {
                clip_name: clip,
                bone: sid(&bone),
                key_index: 0,
                rotation_rad: value,
            },
            format!("clave {bone} rot {value:.2}"),
        );
    } else {
        let Some(local) = effective(&state, &bone) else {
            st.error = format!("Hueso desconocido '{bone}'");
            return;
        };
        let value = local.rotation_rad + delta;
        commit(
            s,
            st,
            RigOp::SetBoneRotation {
                bone: sid(&bone),
                rotation_rad: value,
                snap_rad: 0.0,
            },
            format!("pose {bone} rot {value:.2}"),
        );
    }
}

fn clip_name_of(state: &RigStudioState) -> String {
    match state.selected_pair() {
        Some((_, inst)) => inst
            .active_clip
            .clone()
            .unwrap_or_else(|| "<sin clip activo>".to_owned()),
        None => "<sin clip activo>".to_owned(),
    }
}

/// Traslada la selección (solo ámbito Pose).
pub(super) fn nudge(s: &mut Studio, st: &mut RiggingState, dx: f32, dy: f32) {
    if st.clave {
        st.error = "La traslación se edita en ámbito Pose".to_owned();
        return;
    }
    let Some(bone) = require_bone(st) else { return };
    let Some(state) = require_state(s, st) else {
        return;
    };
    let Some(local) = effective(&state, &bone) else {
        st.error = format!("Hueso desconocido '{bone}'");
        return;
    };
    let (x, y) = (local.translation.x + dx, local.translation.y + dy);
    commit(
        s,
        st,
        RigOp::SetBoneTranslation {
            bone: sid(&bone),
            x,
            y,
            snap_units: 0.0,
        },
        format!("pose {bone} trasl ({x:.1}, {y:.1})"),
    );
}

/// Restaura el punto seleccionado a su base (solo Pose).
pub(super) fn restore_point(s: &mut Studio, st: &mut RiggingState) {
    if st.clave {
        st.error = "Restaurar clave no disponible: gira la clave a su valor base".to_owned();
        return;
    }
    let Some(bone) = require_bone(st) else { return };
    commit(
        s,
        st,
        RigOp::ClearBonePoseOverride { bone: sid(&bone) },
        format!("restaurar {bone}"),
    );
}

/// Invierte la flexión de la cadena IK cuya mano/tobillo
/// es la selección; sin objetivo IK el servicio rechaza
/// y el panel lo muestra sin mutar nada.
pub(super) fn invert_bend(s: &mut Studio, st: &mut RiggingState) {
    let Some(bone) = require_bone(st) else { return };
    commit(
        s,
        st,
        RigOp::InvertIkBend {
            effector: sid(&bone),
        },
        format!("invertir flexión {bone}"),
    );
}

/// Lectura evaluada de la selección: rotación efectiva y
/// posición mundo (FK), más la posición en reposo cuando
/// la comparación Base está activa.
fn readout(state: Option<&RigStudioState>, st: &RiggingState) -> String {
    let Some(state) = state else {
        return "Sin rig en esta escena: abre una escena con rig_studio (guardián).".to_owned();
    };
    let Some(bone) = st.selected.as_deref() else {
        return "Selecciona un hueso en la lista.".to_owned();
    };
    let Some(local) = effective(state, bone) else {
        return format!("Hueso desconocido '{bone}'");
    };
    let parent = parent_of(state, bone).unwrap_or_else(|| "—".to_owned());
    let ambito = if st.clave { "clave 01" } else { "pose" };
    let frames = match state.world_frames(None) {
        Ok(frames) => frames,
        Err(e) => return format!("Rig inválido: {e}"),
    };
    let world = frames
        .get(&sid(bone))
        .map(|(pos, _)| format!("({:.1}, {:.1})", pos.x, pos.y))
        .unwrap_or_else(|| "(?)".to_owned());
    let mut text = format!(
        "{bone} · padre {parent} · rot {:.2} rad · {ambito} · mundo {world}",
        local.rotation_rad
    );
    if st.base {
        let rest = editor_model::rig::Pose::new("");
        if let Ok(rest_world) = state.world_positions(Some(&rest))
            && let Some(pos) = rest_world.get(&sid(bone))
        {
            text.push_str(&format!(" · reposo ({:.1}, {:.1})", pos.x, pos.y));
        }
    }
    text
}

/// Brazo del espacio en el loop de `input`: recoge el clic
/// de botón ya resuelto por el loop de herramientas (o las
/// teclas de rigging), reconstruye las filas solo cuando
/// cambia el conjunto de huesos, aplica la operación y
/// refresca las lecturas desde el documento tipado.
#[allow(clippy::too_many_arguments)]
pub(super) fn handle<LF: QueryFilter>(
    commands: &mut Commands,
    s: &mut Studio,
    st: &mut RiggingState,
    host: Option<Entity>,
    rows: &mut Query<(Entity, &RigBoneRow)>,
    labels: &mut Query<(&RigLabel, &mut Text), LF>,
    click: Option<RigButton>,
    keys: &ButtonInput<KeyCode>,
    shift: bool,
) {
    let state = s.doc.rig_studio();
    let ids: Vec<String> = state.as_ref().map(bone_ids).unwrap_or_default();
    if st
        .selected
        .as_ref()
        .is_none_or(|sel| !ids.iter().any(|id| id == sel))
    {
        st.selected = ids.first().cloned();
    }
    if ids != st.bones {
        let stale: Vec<Entity> = rows.iter().map(|(e, _)| e).collect();
        for entity in stale {
            commands.entity(entity).despawn();
        }
        st.bones = ids.clone();
        if let (Some(host), Some(state_ref)) = (host, state.as_ref()) {
            for id in &ids {
                let child = commands
                    .spawn(bone_button(id, &bone_label(state_ref, id)))
                    .id();
                commands.entity(host).add_child(child);
            }
        }
    }
    match click {
        Some(RigButton::Bone(id)) => {
            st.selected = Some(id);
            st.error.clear();
        }
        Some(RigButton::Step(delta)) => step_rotation(s, st, delta),
        Some(RigButton::Nudge { dx, dy }) => nudge(s, st, dx, dy),
        Some(RigButton::ToggleClave) => {
            st.clave = !st.clave;
            st.error.clear();
            st.notice = format!(
                "ámbito {}",
                if st.clave {
                    "Clave (fotograma 01)"
                } else {
                    "Pose"
                }
            );
        }
        Some(RigButton::ToggleBase) => {
            st.base = !st.base;
        }
        Some(RigButton::Restore) => restore_point(s, st),
        Some(RigButton::InvertBend) => invert_bend(s, st),
        None => {
            let mult = if shift { 10.0 } else { 1.0 };
            if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::ArrowDown) {
                let dir: i32 = if keys.just_pressed(KeyCode::ArrowUp) {
                    -1
                } else {
                    1
                };
                if !ids.is_empty() {
                    let at = st
                        .selected
                        .as_ref()
                        .and_then(|sel| ids.iter().position(|id| id == sel))
                        .unwrap_or(0);
                    let next = (at as i32 + dir).rem_euclid(ids.len() as i32) as usize;
                    st.selected = Some(ids[next].clone());
                    st.error.clear();
                }
            } else if keys.just_pressed(KeyCode::ArrowLeft) {
                step_rotation(s, st, -ROT_STEP * mult);
            } else if keys.just_pressed(KeyCode::ArrowRight) {
                step_rotation(s, st, ROT_STEP * mult);
            }
        }
    }
    // Coherencia envelope↔documento: una revisión rig
    // nueva (commit propio, undo/redo u otra vía dentro
    // del espacio) se resincroniza a la clave JSON.
    let rev = current_rig_revision(&s.doc);
    if rev != st.synced_rev {
        sync_rig_json(s);
        st.synced_rev = rev;
    }
    let fresh = s.doc.rig_studio();
    let readout = readout(fresh.as_ref(), st);
    let mode = if st.clave {
        "Modo: Clave".to_owned()
    } else {
        "Modo: Pose".to_owned()
    };
    let error_line = if st.error.is_empty() {
        st.notice.clone()
    } else {
        st.error.clone()
    };
    for (kind, mut text) in labels.iter_mut() {
        let value = match kind {
            RigLabel::Readout => &readout,
            RigLabel::Error => &error_line,
            RigLabel::Mode => &mode,
        };
        if text.0 != *value {
            text.0 = value.clone();
        }
    }
}

// ─── TASK-824 (E4-01 R07) rigging-space tests ─────────────
// Headless twin (same shape as `space_tests` in studio_ui):
// the real `setup`/`input`/`apply`/`refresh` systems over a
// scene whose `rig_studio` is the biped guardian template.
// Live-window gestures stay NOT_RUN until the Xvfb pass.
#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::{ButtonState, InputPlugin, keyboard::KeyboardInput, mouse::MouseButtonInput};
    use bevy::window::WindowFocused;
    use editor_model::SceneDocument;
    use editor_model::rig_contract::rig_revision;
    use serde_json::json;
    use std::fs;

    fn rig_state(with_walk_clip: bool) -> RigStudioState {
        let service = RigService::new(Principal::User);
        let mut state = service
            .apply_op(
                &SceneDocument::default(),
                Some(""),
                &RigOp::CreateFromTemplateSlug {
                    slug: "biped".to_string(),
                    size: 180.0,
                    seed: 42,
                },
            )
            .expect("create biped rig")
            .state;
        if with_walk_clip {
            state.generate_walk_clip("walk").expect("walk clip");
        }
        state
    }

    /// First bone of the fixture carrying a rotation key in
    /// the active clip (the clave-mode subject).
    fn clave_bone(state: &RigStudioState) -> String {
        let (_, inst) = state.selected_pair().expect("selected pair");
        let clip = inst
            .clips
            .iter()
            .find(|c| Some(&c.name) == inst.active_clip.as_ref())
            .expect("active clip");
        clip.tracks
            .iter()
            .find(|t| !t.rotation.is_empty())
            .expect("track with rotation keys")
            .bone
            .as_str()
            .to_owned()
    }

    fn clave_value(state: &RigStudioState, bone: &str) -> f32 {
        let (_, inst) = state.selected_pair().expect("selected pair");
        let clip = inst
            .clips
            .iter()
            .find(|c| Some(&c.name) == inst.active_clip.as_ref())
            .expect("active clip");
        clip.tracks
            .iter()
            .find(|t| t.bone.as_str() == bone)
            .and_then(|t| t.rotation.first())
            .expect("rotation key 01")
            .rotation_rad
    }

    fn scene_file(
        tag: &str,
        state: Option<&RigStudioState>,
    ) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("mcode-824-rigging-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("room.scene.json");
        let actor = json!({"id": "p", "name": "Guardian", "components": [
            {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
            {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}, "anchor": "Center"}},
        ]});
        let mut scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [actor]
        });
        if let Some(state) = state {
            scene["rig_studio"] = serde_json::to_value(state).unwrap();
        }
        fs::write(&path, scene.to_string()).unwrap();
        (dir, path)
    }

    fn rig_app(scene_path: &std::path::Path) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(InputPlugin);
        app.add_message::<WindowFocused>();
        app.add_message::<bevy::window::WindowCloseRequested>();
        app.add_message::<bevy::window::FileDragAndDrop>();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<crate::frame_rate::WindowRate>();
        app.init_resource::<PlayerWindowState>();
        app.init_resource::<MatchState>();
        app.insert_resource(PlayMode::Edit);
        let dir = scene_path.parent().unwrap().to_path_buf();
        app.insert_resource(crate::resolve_identity(
            scene_path,
            Some(&dir),
            "Room",
            "main",
        ));
        app.insert_resource(crate::studio::Studio::read(scene_path).unwrap());
        app.add_systems(Startup, super::super::setup);
        app.add_systems(Update, (input, crate::studio::apply, refresh).chain());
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

    /// Open the app on the Rigging space with rows built.
    fn rigging_app(tag: &str, with_clip: bool) -> (App, RigStudioState) {
        let state = rig_state(with_clip);
        let (_, path) = scene_file(tag, Some(&state));
        let mut app = rig_app(&path);
        app.update();
        tap_key(&mut app, KeyCode::Digit4);
        app.update();
        app.update();
        (app, state)
    }

    fn bone_row(app: &mut App, bone: &str) -> Entity {
        let world = app.world_mut();
        let mut query = world.query::<(&RigButton, Entity)>();
        query
            .iter(world)
            .find(|(b, _)| matches!(b, RigButton::Bone(id) if id == bone))
            .map(|(_, e)| e)
            .unwrap_or_else(|| panic!("no rig row for {bone}"))
    }

    fn label_text(app: &mut App, kind: RigLabel) -> String {
        let world = app.world_mut();
        let mut query = world.query::<(&RigLabel, &Text)>();
        query
            .iter(world)
            .find(|(label, _)| **label == kind)
            .map(|(_, text)| text.0.clone())
            .unwrap_or_else(|| panic!("no rig label {kind:?}"))
    }

    fn doc_state(app: &App) -> RigStudioState {
        app.world()
            .resource::<crate::studio::Studio>()
            .doc
            .rig_studio()
            .expect("rig state in document")
    }

    fn chest_rotation(state: &RigStudioState) -> Option<f32> {
        let (_, inst) = state.selected_pair()?;
        inst.pose
            .overrides
            .get(&sid("chest"))
            .and_then(|ov| ov.rotation_rad)
    }

    #[test]
    fn panel_lists_biped_bones_and_click_selects_chest() {
        let (mut app, fixture) = rigging_app("lista", false);
        let expected = bone_ids(&fixture);
        assert!(expected.len() > 10, "biped bones: {expected:?}");
        assert!(expected.iter().any(|b| b == "chest"));
        {
            let world = app.world_mut();
            let mut query = world.query::<&RigBoneRow>();
            assert_eq!(query.iter(world).count(), expected.len());
        }
        let chest = bone_row(&mut app, "chest");
        click_entity(&mut app, chest);
        app.update();
        let selected = app.world().resource::<RiggingState>().selected.clone();
        assert_eq!(selected.as_deref(), Some("chest"));
        let readout = label_text(&mut app, RigLabel::Readout);
        assert!(readout.contains("chest"), "readout: {readout}");
        assert!(readout.contains("padre"), "readout names parent: {readout}");
    }

    #[test]
    fn arrows_pose_chest_to_0_23_with_doc_json_readout_coherence() {
        let (mut app, fixture) = rigging_app("pose023", false);
        let rest_hand = fixture
            .world_positions(None)
            .unwrap()
            .get(&sid("hand_right"))
            .copied()
            .unwrap();
        let chest = bone_row(&mut app, "chest");
        click_entity(&mut app, chest);
        app.update();
        for _ in 0..23 {
            tap_key(&mut app, KeyCode::ArrowRight);
        }
        app.update();
        let state = doc_state(&app);
        let rot = chest_rotation(&state).expect("chest pose override");
        assert!((rot - 0.23).abs() < 1e-3, "chest rotation {rot}");
        let (_, inst) = state.selected_pair().unwrap();
        assert!(
            !inst.pose.overrides.contains_key(&sid("hand_left")),
            "other branch untouched"
        );
        // Envelope JSON describes the same rig revision.
        let studio = app.world().resource::<crate::studio::Studio>();
        let encoded: RigStudioState =
            serde_json::from_value(studio.json["rig_studio"].clone()).expect("json rig");
        assert_eq!(rig_revision(&encoded), rig_revision(&state));
        // Representation readback + evaluated world moved.
        let readout = label_text(&mut app, RigLabel::Readout);
        assert!(readout.contains("0.23"), "readout: {readout}");
        let moved = state
            .world_positions(None)
            .unwrap()
            .get(&sid("hand_right"))
            .copied()
            .unwrap();
        let dist = ((moved.x - rest_hand.x).powi(2) + (moved.y - rest_hand.y).powi(2)).sqrt();
        assert!(
            dist > 0.01,
            "descendant follows chest: ({:.1}, {:.1}) -> ({:.1}, {:.1})",
            rest_hand.x,
            rest_hand.y,
            moved.x,
            moved.y
        );
    }

    #[test]
    fn clave_mode_edits_clip_key_01_without_touching_pose() {
        let (mut app, fixture) = rigging_app("clave", true);
        let bone = clave_bone(&fixture);
        let before = clave_value(&fixture, &bone);
        let row = bone_row(&mut app, &bone);
        click_entity(&mut app, row);
        app.update();
        // Toggle Pose -> Clave through the real button.
        let toggle = {
            let world = app.world_mut();
            let mut query = world.query::<(&RigButton, Entity)>();
            query
                .iter(world)
                .find(|(b, _)| matches!(b, RigButton::ToggleClave))
                .map(|(_, e)| e)
                .expect("clave toggle button")
        };
        click_entity(&mut app, toggle);
        app.update();
        assert!(app.world().resource::<RiggingState>().clave);
        tap_key(&mut app, KeyCode::ArrowRight);
        tap_key(&mut app, KeyCode::ArrowRight);
        app.update();
        let state = doc_state(&app);
        let after = clave_value(&state, &bone);
        assert!(
            (after - (before + 0.02)).abs() < 1e-3,
            "clip key01 {before} -> {after}"
        );
        let (_, inst) = state.selected_pair().unwrap();
        let pose_rot = inst
            .pose
            .overrides
            .get(&sid(&bone))
            .and_then(|ov| ov.rotation_rad);
        assert_eq!(pose_rot, None, "clave edit never writes pose override");
        let readout = label_text(&mut app, RigLabel::Readout);
        assert!(readout.contains("clave 01"), "readout: {readout}");
    }

    #[test]
    fn negative_unknown_bone_keeps_document_revision() {
        let state = rig_state(false);
        let (_, path) = scene_file("negativo", Some(&state));
        let mut studio = crate::studio::Studio::read(&path).unwrap();
        let rev_before = current_rig_revision(&studio.doc);
        let json_before = studio.json.clone();
        let mut panel = RiggingState {
            selected: Some("ghost_bone".to_owned()),
            ..Default::default()
        };
        step_rotation(&mut studio, &mut panel, ROT_STEP);
        assert!(
            panel.error.contains("ghost_bone"),
            "error names bone: {}",
            panel.error
        );
        assert_eq!(current_rig_revision(&studio.doc), rev_before);
        assert_eq!(studio.json, json_before, "rejection mutates nothing");
    }

    #[test]
    fn no_rig_scene_shows_empty_panel_and_step_errors_without_mutating() {
        let (_, path) = scene_file("sinrig", None);
        let mut app = rig_app(&path);
        app.update();
        tap_key(&mut app, KeyCode::Digit4);
        app.update();
        app.update();
        {
            let world = app.world_mut();
            let mut query = world.query::<&RigBoneRow>();
            assert_eq!(query.iter(world).count(), 0);
        }
        let readout = label_text(&mut app, RigLabel::Readout);
        assert!(readout.contains("Sin rig"), "readout: {readout}");
        let mut studio = app
            .world_mut()
            .remove_resource::<crate::studio::Studio>()
            .unwrap();
        let json_before = studio.json.clone();
        let mut panel = RiggingState {
            selected: Some("chest".to_owned()),
            ..Default::default()
        };
        step_rotation(&mut studio, &mut panel, ROT_STEP);
        assert!(panel.error.contains("Sin rig"), "error: {}", panel.error);
        assert_eq!(studio.json, json_before);
        assert!(studio.doc.rig_studio().is_none());
        app.world_mut().insert_resource(studio);
    }

    #[test]
    fn undo_after_rotation_restores_rest_in_doc_envelope_and_readout() {
        let (mut app, fixture) = rigging_app("undo", false);
        let rest_rot = {
            let (_, inst) = fixture.selected_pair().unwrap();
            inst.pose
                .overrides
                .get(&sid("chest"))
                .and_then(|ov| ov.rotation_rad)
                .unwrap_or(0.0)
        };
        let chest = bone_row(&mut app, "chest");
        click_entity(&mut app, chest);
        app.update();
        tap_key(&mut app, KeyCode::ArrowRight);
        app.update();
        assert!(chest_rotation(&doc_state(&app)).is_some());
        let undo = {
            let world = app.world_mut();
            let mut query = world.query::<(&Tool, Entity)>();
            query
                .iter(world)
                .find(|(tool, _)| matches!(tool.0, Action::Undo))
                .map(|(_, e)| e)
                .expect("undo tool")
        };
        click_entity(&mut app, undo);
        app.update();
        app.update();
        let state = doc_state(&app);
        let now = chest_rotation(&state).unwrap_or(rest_rot);
        assert!(
            (now - rest_rot).abs() < 1e-6,
            "undo restores rest rotation {rest_rot}, got {now}"
        );
        let studio = app.world().resource::<crate::studio::Studio>();
        let encoded: RigStudioState =
            serde_json::from_value(studio.json["rig_studio"].clone()).expect("json rig");
        assert_eq!(rig_revision(&encoded), rig_revision(&state));
        let readout = label_text(&mut app, RigLabel::Readout);
        assert!(
            readout.contains(&format!("rot {rest_rot:.2}")),
            "readout back at rest: {readout}"
        );
    }
}
