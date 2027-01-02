//! TASK-824 (Studio E4-01, reapertura R07) + TASK-825
//! (Studio E4-02, reapertura R07): contenido del espacio
//! 4 «Rigging» de la ventana nativa.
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
//! TASK-825 (obligaciones UI-R16/UI-R17): la representación
//! viva del rig (jerarquía, piezas de slot y malla de piel
//! de `rig_runtime`, con la piel parentada bajo `RigRoot`)
//! se materializa en el lienzo de la ventana vía
//! [`SyncRigLive`] (un `Command` diferido que consume
//! `sync_rig_studio` y `RigPreviewState` integrados, sin
//! tocar el dominio rig) y se resincroniza solo cuando
//! cambia la revisión rig o la visibilidad local. El
//! botón «Piel» alterna la visibilidad de la piel
//! (piezas y malla) conservando los puntos (marcadores de hueso)
//! editables (UI-R16); la bandeja de pieles cambia la
//! piel activa de la instancia vía `RigOp::SetActiveSkin`
//! (documento, historial y JSON guardado; la
//! representación se reskinea en la misma pasada). El
//! botón «Huesos» alterna los marcadores de hueso
//! (UI-R17): con los huesos ocultos la edición (rotar,
//! trasladar, restaurar, flexión IK) se bloquea con
//! error visible y el documento intacto —nunca una
//! edición invisible— y seleccionar un hueso en la lista
//! (o con ↑/↓) vuelve a mostrarlos.
//! `piel_oculta`/`huesos_ocultos` son estado de vista del
//! espacio (nunca viajan al documento): ocultar piel o
//! huesos no altera pose, piel activa ni revisión.
//!
//! Pendiente declarado (ver comentario de evidencia en
//! TASK-825): pulsar la piel sobre el lienzo para
//! «entrar» desde huesos ocultos exige enrutado de puntero
//! del lienzo en `studio_ui.rs` (fuera de esta reserva;
//! cero diff allí por diseño); selección espacial sobre
//! el lienzo con zoom (UI-R02), IK por arrastre con anillo
//! de alcance (UI-R10–R13), overlay Base con líneas
//! (UI-R07, aquí comparación textual), transporte de
//! poses (UI-R15) y coordenadas del clip raster «Correr»
//! de Isla (UI-R03–R06, dependen de E3-01/TASK-822; el
//! lane `animation.rs` ya está integrado en la base
//! fusionada). La representación viva permanece en el
//! mundo tras salir del espacio (como en la vista previa
//! de edición integrada); se desincroniza al volver.

use super::super::Studio;
use super::*;
use bevy::ecs::query::QueryFilter;
use bevy::ecs::system::Command;
use bevy::prelude::*;
use editor_application::RigService;
use editor_bevy::geometry_mesh::mesh_from_geometry;
use editor_bevy::rig_runtime::{RigPreviewState, sync_rig_studio};
use editor_model::Principal;
use editor_model::geometry::MeshGeometry;
use editor_model::ids::StableId;
use editor_model::rig_contract::{RigOp, current_rig_revision};
use editor_model::rig_studio::{RIG_STUDIO_KEY, RigStudioState};
use std::collections::BTreeMap;

/// Paso de rotación de un clic de botón / pulsación de
/// flecha (radianes). Con Shift las flechas multiplican ×10.
pub(super) const ROT_STEP: f32 = 0.01;
/// Paso de traslación de los botones X/Y (unidades de rig).
pub(super) const TRANS_STEP: f32 = 1.0;

/// Estado local del espacio (nunca viaja al documento):
/// selección de hueso, ámbito editable (pose/clave),
/// comparación Base, último error/aviso legible, huesos
/// ya materializados como filas y última revisión rig
/// resincronizada al envelope JSON. `piel_oculta` /
/// `huesos_ocultos` (TASK-825, UI-R16/UI-R17) son
/// visibilidad de vista sobre la representación viva —
/// falsos por defecto (piel y huesos visibles) — y
/// `live_*` registran lo ya aplicado al mundo para
/// encolar [`SyncRigLive`] solo ante un cambio real.
#[derive(Resource, Default)]
pub(crate) struct RiggingState {
    pub(super) selected: Option<String>,
    pub(super) clave: bool,
    pub(super) base: bool,
    pub(super) error: String,
    pub(super) notice: String,
    pub(super) bones: Vec<String>,
    pub(super) synced_rev: Option<String>,
    /// Piel (piezas + malla) oculta en el lienzo (UI-R16).
    pub(super) piel_oculta: bool,
    /// Marcadores de hueso ocultos; edición bloqueada
    /// mientras dure (UI-R17, sin edición invisible).
    pub(super) huesos_ocultos: bool,
    /// Ids de piel de la instancia seleccionada ya
    /// materializados como bandeja, y sus entidades.
    pub(super) skins: Vec<String>,
    pub(super) skin_rows: Vec<Entity>,
    /// Última revisión/valores encolados a la
    /// representación viva (`None` = nunca encolado).
    pub(super) live_rev: Option<String>,
    pub(super) live_piel_oculta: bool,
    pub(super) live_huesos_ocultos: bool,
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
    /// Alterna la visibilidad de la piel en el lienzo
    /// (TASK-825, UI-R16): vista local, sin tocar el
    /// documento; los puntos siguen editables.
    TogglePiel,
    /// Alterna la visibilidad de los marcadores de
    /// hueso (TASK-825, UI-R17): ocultos bloquean la
    /// edición; seleccionar un hueso los vuelve a mostrar.
    ToggleHuesos,
    /// Bandeja de pieles: activa esa piel en la
    /// instancia seleccionada (`SetActiveSkin`, documento).
    Skin(String),
}

/// Marcador de fila de hueso (para reconstruir la lista
/// solo cuando cambia el conjunto de huesos).
#[derive(Component)]
pub(crate) struct RigBoneRow;

/// Marcador de fila de la bandeja de pieles (su
/// reconstrucción la gobiernan las entidades guardadas
/// en [`RiggingState::skin_rows`], sin consulta nueva).
#[derive(Component)]
pub(crate) struct RigSkinRow;

/// Anfitrión de las filas de huesos dentro del shell.
#[derive(Component)]
pub(crate) struct RigPanelHost;

/// Textos vivos del panel actualizados desde el documento.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RigLabel {
    Readout,
    Error,
    Mode,
    /// Etiqueta viva del botón Piel (UI-R16).
    Piel,
    /// Etiqueta viva del botón Huesos (UI-R17).
    Huesos,
    /// Línea de estado: piel activa y visibilidades.
    Skin,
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

fn skin_button(id: &str, label: &str) -> impl Bundle {
    (
        RigButton::Skin(id.to_owned()),
        RigSkinRow,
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

/// Botón con etiqueta viva (patrón `ToggleClave`): el
/// texto hijo lleva su [`RigLabel`] y `handle` lo
/// refresca desde el estado de vista.
fn labelled_rig_button(label_kind: RigLabel, initial: &str, action: RigButton) -> impl Bundle {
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
        children![(label_kind, text(initial, 13., INK))],
    )
}

/// Shell del espacio 4: mismo marcador `SpaceShell`
/// que `space_shell` (la visibilidad la sigue gobernando
/// `refresh`), con el panel de rigging como contenido.
/// TASK-825: la altura queda acotada a la banda del
/// panel (en vez de estirar a toda la fila como los
/// demás shells) para que la representación viva del
/// rig —piezas, malla y marcadores en el lienzo— se vea
/// bajo el panel mientras se posa; con altura completa
/// el fondo opaco del shell la taparía entera.
pub(super) fn rigging_shell() -> impl Bundle {
    (
        SpaceShell(StudioSpace::Rigging),
        Hovered::default(),
        Pickable::default(),
        Node {
            display: Display::None,
            flex_grow: 1.0,
            height: px(230),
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
                    labelled_rig_button(RigLabel::Piel, "Piel: visible", RigButton::TogglePiel,),
                    labelled_rig_button(
                        RigLabel::Huesos,
                        "Huesos: visibles",
                        RigButton::ToggleHuesos,
                    ),
                ],
            ),
            (RigLabel::Skin, text("", 13., HINT)),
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

/// Pieles de la definición de la instancia seleccionada,
/// en orden de registro (la bandeja TASK-825).
pub(super) fn skin_ids(state: &RigStudioState) -> Vec<String> {
    match state.selected_pair() {
        Some((def, _)) => def
            .slot_rig
            .skins
            .iter()
            .map(|skin| skin.id.as_str().to_owned())
            .collect(),
        None => state
            .slot_rig
            .skins
            .iter()
            .map(|skin| skin.id.as_str().to_owned())
            .collect(),
    }
}

/// Piel activa de la instancia seleccionada.
fn active_skin_id(state: &RigStudioState) -> String {
    match state.selected_pair() {
        Some((_, inst)) => inst.active_skin.as_str().to_owned(),
        None => state.active_skin.as_str().to_owned(),
    }
}

/// Guarda UI-R17: con los huesos ocultos no se edita un
/// punto invisible. Devuelve `false` dejando error legible
/// (el documento queda intacto por construcción: ningún
/// `RigOp` llega a ejecutarse).
fn require_bones_visible(st: &mut RiggingState) -> bool {
    if st.huesos_ocultos {
        st.error = "Huesos ocultos: selecciona un hueso en la lista para volver a mostrarlos y editar (edición invisible bloqueada)".to_owned();
        false
    } else {
        true
    }
}

/// Desplazamiento vertical de presentación de la raíz
/// viva en esta ventana (TASK-825): la colocación por
/// defecto del núcleo (`default_instance_transform`)
/// deja el cuerpo centrado en el origen, y con el panel
/// de rigging abierto sobre el lienzo la parte superior
/// del guardián quedaría tapada por la banda del panel.
/// La raíz se presenta 140 unidades más abajo —solo
/// presentación, como el stagger horizontal integrado—;
/// poses, pieles y jerarquía no cambian.
pub(super) const RIG_LIVE_ROOT_Y: f32 = -140.0;

/// Marcadores de hueso mantenidos por la representación
/// viva del espacio: un punto visible parentado bajo cada
/// entidad de hueso (las entidades `RigBone` integradas
/// no llevan malla, solo jerarquía), creado una vez y
/// reutilizado entre sincronizaciones. Los handles de
/// malla/material se crean una sola vez por mundo.
#[derive(Resource, Default)]
struct RigLiveMarkers {
    map: BTreeMap<(String, String), Entity>,
    mesh: Option<Handle<Mesh>>,
    material: Option<Handle<bevy::sprite_render::ColorMaterial>>,
}

/// Comando diferido TASK-825: materializa/resincroniza la
/// representación viva del rig en el lienzo de la ventana
/// consumiendo el seam integrado (`sync_rig_studio` +
/// `RigPreviewState`, los mismos del preview — consumo
/// puro, sin tocar `rig_runtime`) y aplica la visibilidad
/// local de vista: piel (piezas de slot + malla de piel)
/// y marcadores de hueso. Un rechazo de sync conserva la
/// última representación buena (contrato del seam), aun
/// aplica la visibilidad local sobre ella y deja el error
/// tipado en el panel; nunca rompe la escena.
/// Se encola desde `handle` solo cuando cambia la
/// revisión rig o la visibilidad (campos `live_*`).
struct SyncRigLive {
    state: Option<RigStudioState>,
    piel_oculta: bool,
    huesos_ocultos: bool,
}

impl Command for SyncRigLive {
    type Out = ();

    fn apply(self, world: &mut World) {
        if world.get_resource::<RigLiveMarkers>().is_none() {
            world.insert_resource(RigLiveMarkers::default());
        }
        // Patrón del sistema de preview integrado: se toma
        // el recurso para pasar `&mut World` y
        // `&mut RigPreviewState` a la vez al núcleo de sync.
        let mut preview = world
            .remove_resource::<RigPreviewState>()
            .unwrap_or_default();
        let sync_result = sync_rig_studio(world, &mut preview, self.state.as_ref(), false, 0.0);
        let piel_vis = if self.piel_oculta {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        let mut piel_entities: Vec<Entity> = Vec::new();
        let mut root_entities: Vec<Entity> = Vec::new();
        let mut desired: Vec<((String, String), Entity)> = Vec::new();
        if let Some(runtime) = preview.runtime.as_ref() {
            for live in runtime.instances.values() {
                root_entities.push(live.rig.root);
                if let Some(entity) = live.skinned_mesh {
                    piel_entities.push(entity);
                }
                piel_entities.extend(live.slots.slots.values().copied());
                for (bone_id, bone_entity) in &live.rig.bones {
                    desired.push((
                        (
                            live.instance_id.as_str().to_owned(),
                            bone_id.as_str().to_owned(),
                        ),
                        *bone_entity,
                    ));
                }
            }
        }
        world.insert_resource(preview);
        for root in root_entities {
            if let Ok(mut entity_mut) = world.get_entity_mut(root)
                && let Some(mut transform) = entity_mut.get_mut::<Transform>()
            {
                transform.translation.y = RIG_LIVE_ROOT_Y;
            }
        }
        if let Err(error) = &sync_result
            && let Some(mut panel) = world.get_resource_mut::<RiggingState>()
        {
            panel.error = format!("rig_error representación: {error}");
        }
        for entity in piel_entities {
            if let Ok(mut entity_mut) = world.get_entity_mut(entity) {
                entity_mut.insert(piel_vis);
            }
        }
        // Marcadores de hueso: crear/reutilizar bajo cada
        // hueso vivo, visibilidad local, y retirar los que
        // ya no corresponden a ningún hueso del runtime.
        let huesos_vis = if self.huesos_ocultos {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        let assets_ready = world.contains_resource::<Assets<Mesh>>()
            && world.contains_resource::<Assets<bevy::sprite_render::ColorMaterial>>();
        if assets_ready {
            if world.resource::<RigLiveMarkers>().mesh.is_none() {
                let quad = MeshGeometry {
                    vertices: vec![
                        editor_model::Vec2::new(-4.0, -4.0),
                        editor_model::Vec2::new(4.0, -4.0),
                        editor_model::Vec2::new(4.0, 4.0),
                        editor_model::Vec2::new(-4.0, 4.0),
                    ],
                    indices: vec![0, 1, 2, 0, 2, 3],
                };
                let mesh = world
                    .resource_mut::<Assets<Mesh>>()
                    .add(mesh_from_geometry(&quad));
                let material = world
                    .resource_mut::<Assets<bevy::sprite_render::ColorMaterial>>()
                    .add(bevy::sprite_render::ColorMaterial::from(
                        bevy::color::Color::srgb(1.0, 0.85, 0.2),
                    ));
                let mut markers = world.resource_mut::<RigLiveMarkers>();
                markers.mesh = Some(mesh);
                markers.material = Some(material);
            }
            let (mesh_handle, material_handle) = {
                let markers = world.resource::<RigLiveMarkers>();
                (
                    markers.mesh.clone().expect("marker mesh just built"),
                    markers
                        .material
                        .clone()
                        .expect("marker material just built"),
                )
            };
            let desired_map: BTreeMap<(String, String), Entity> = desired.iter().cloned().collect();
            // Retirar marcadores huérfanos (hueso/instancia
            // desaparecidos tras un rebuild del sync).
            let mut stale: Vec<Entity> = Vec::new();
            {
                let markers = world.resource::<RigLiveMarkers>();
                for (key, entity) in &markers.map {
                    if desired_map.get(key) != Some(entity) {
                        stale.push(*entity);
                    }
                }
            }
            for entity in stale {
                if world.get_entity(entity).is_ok() {
                    world.despawn(entity);
                }
            }
            {
                let mut markers = world.resource_mut::<RigLiveMarkers>();
                markers
                    .map
                    .retain(|key, entity| desired_map.get(key) == Some(entity));
            }
            for (key, bone_entity) in &desired {
                let existing = world.resource::<RigLiveMarkers>().map.get(key).copied();
                let valid = existing.is_some_and(|marker| {
                    world.get_entity(marker).is_ok()
                        && world.get::<ChildOf>(marker).map(|c| c.parent()) == Some(*bone_entity)
                });
                if !valid {
                    if let Some(marker) = existing
                        && world.get_entity(marker).is_ok()
                    {
                        world.despawn(marker);
                    }
                    let marker = world
                        .spawn((
                            Name::new(format!("RigBoneMarker {}", key.1)),
                            Transform::from_translation(Vec3::new(0.0, 0.0, 2.0)),
                            Mesh2d(mesh_handle.clone()),
                            MeshMaterial2d(material_handle.clone()),
                        ))
                        .id();
                    world.entity_mut(*bone_entity).add_child(marker);
                    world
                        .resource_mut::<RigLiveMarkers>()
                        .map
                        .insert(key.clone(), marker);
                }
                let marker = world
                    .resource::<RigLiveMarkers>()
                    .map
                    .get(key)
                    .copied()
                    .expect("marker present after ensure");
                if let Ok(mut entity_mut) = world.get_entity_mut(marker) {
                    entity_mut.insert(huesos_vis);
                }
            }
        }
    }
}

/// Gira la selección un paso en el ámbito activo.
pub(super) fn step_rotation(s: &mut Studio, st: &mut RiggingState, delta: f32) {
    if !require_bones_visible(st) {
        return;
    }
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
    if !require_bones_visible(st) {
        return;
    }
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
    if !require_bones_visible(st) {
        return;
    }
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
    if !require_bones_visible(st) {
        return;
    }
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
    // TASK-825 bandeja de pieles: se reconstruye solo
    // cuando cambia el conjunto de pieles (las entidades
    // se guardan en el estado; sin consulta nueva).
    let skin_list: Vec<String> = state.as_ref().map(skin_ids).unwrap_or_default();
    if skin_list != st.skins {
        for entity in st.skin_rows.drain(..) {
            commands.entity(entity).despawn();
        }
        st.skins = skin_list.clone();
        if let (Some(host), Some(_)) = (host, state.as_ref()) {
            for id in &skin_list {
                let child = commands.spawn(skin_button(id, &format!("Piel: {id}"))).id();
                commands.entity(host).add_child(child);
                st.skin_rows.push(child);
            }
        }
    }
    match click {
        Some(RigButton::Bone(id)) => {
            st.selected = Some(id);
            // UI-R17: seleccionar una articulación en la
            // lista vuelve a mostrar los huesos.
            if st.huesos_ocultos {
                st.notice = "Huesos visibles".to_owned();
            }
            st.huesos_ocultos = false;
            st.error.clear();
        }
        Some(RigButton::TogglePiel) => {
            if require_state(s, st).is_some() {
                st.piel_oculta = !st.piel_oculta;
                st.error.clear();
                st.notice = if st.piel_oculta {
                    "Piel oculta: los huesos siguen visibles y editables".to_owned()
                } else {
                    "Piel visible".to_owned()
                };
            }
        }
        Some(RigButton::ToggleHuesos) => {
            if require_state(s, st).is_some() {
                st.huesos_ocultos = !st.huesos_ocultos;
                st.error.clear();
                st.notice = if st.huesos_ocultos {
                    "Huesos ocultos: la piel sigue visible; editar se desbloquea al seleccionar un hueso en la lista".to_owned()
                } else {
                    "Huesos visibles".to_owned()
                };
            }
        }
        Some(RigButton::Skin(id)) => {
            if let Some(state_now) = require_state(s, st) {
                if active_skin_id(&state_now) == id {
                    st.error.clear();
                    st.notice = format!("Piel {id} ya es la activa");
                } else {
                    commit(
                        s,
                        st,
                        RigOp::SetActiveSkin { skin: sid(&id) },
                        format!("piel {id}"),
                    );
                }
            }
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
                    // Seleccionar con ↑/↓ también vuelve a
                    // mostrar los huesos (UI-R17): la
                    // edición posterior nunca es invisible.
                    st.huesos_ocultos = false;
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
        st.synced_rev = rev.clone();
    }
    // TASK-825: la representación viva se resincroniza
    // solo cuando la revisión rig o la visibilidad local
    // cambian (el núcleo integrado además guarda por
    // igualdad/revisión). Sin cambio no se encola nada:
    // en una escena sin rig nunca se materializa nada.
    if rev != st.live_rev
        || st.live_piel_oculta != st.piel_oculta
        || st.live_huesos_ocultos != st.huesos_ocultos
    {
        commands.queue(SyncRigLive {
            state: s.doc.rig_studio(),
            piel_oculta: st.piel_oculta,
            huesos_ocultos: st.huesos_ocultos,
        });
        st.live_rev = rev;
        st.live_piel_oculta = st.piel_oculta;
        st.live_huesos_ocultos = st.huesos_ocultos;
    }
    let fresh = s.doc.rig_studio();
    let readout = readout(fresh.as_ref(), st);
    let mode = if st.clave {
        "Modo: Clave".to_owned()
    } else {
        "Modo: Pose".to_owned()
    };
    let piel_label = if st.piel_oculta {
        "Piel: oculta".to_owned()
    } else {
        "Piel: visible".to_owned()
    };
    let huesos_label = if st.huesos_ocultos {
        "Huesos: ocultos".to_owned()
    } else {
        "Huesos: visibles".to_owned()
    };
    let skin_line = match fresh.as_ref() {
        Some(state_now) => {
            let piel_txt = if st.piel_oculta {
                "piel oculta (puntos editables)"
            } else {
                "piel visible"
            };
            let huesos_txt = if st.huesos_ocultos {
                "huesos ocultos (edición bloqueada)"
            } else {
                "huesos visibles"
            };
            format!(
                "Piel activa: {} · {piel_txt} · {huesos_txt}",
                active_skin_id(state_now)
            )
        }
        None => "Sin piel: esta escena no tiene rig".to_owned(),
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
            RigLabel::Piel => &piel_label,
            RigLabel::Huesos => &huesos_label,
            RigLabel::Skin => &skin_line,
        };
        if text.0 != *value {
            text.0 = value.clone();
        }
    }
}

// ─── TASK-824 (E4-01 R07) + TASK-825 (E4-02 R07) ──────────
// rigging-space tests. Headless twin (same shape as
// `space_tests` in studio_ui): the real `setup`/`input`/
// `apply`/`refresh` systems over a scene whose `rig_studio`
// is the biped guardian template, now with the live
// representation materialized by `SyncRigLive` (same
// `sync_rig_studio` core as the integrated preview). The
// Xvfb window pass adds the pixel-level capture on top.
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
        // TASK-825: la representación viva necesita
        // propagación de transformas y assets de malla/
        // material (en la ventana los da DefaultPlugins).
        app.add_plugins(bevy::transform::TransformPlugin);
        app.add_message::<WindowFocused>();
        app.add_message::<bevy::window::WindowCloseRequested>();
        app.add_message::<bevy::window::FileDragAndDrop>();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<Assets<Mesh>>();
        app.init_resource::<Assets<bevy::sprite_render::ColorMaterial>>();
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
        rigging_app_with(tag, rig_state(with_clip))
    }

    /// Same opening over an explicit fixture state; also
    /// returns the scene path (for the save/reopen leg).
    fn rigging_app_with(tag: &str, state: RigStudioState) -> (App, RigStudioState) {
        let (_, path) = scene_file(tag, Some(&state));
        let mut app = rig_app(&path);
        app.update();
        tap_key(&mut app, KeyCode::Digit4);
        app.update();
        app.update();
        app.update();
        (app, state)
    }

    /// Biped fixture with a second skin (`skin_b`, gold
    /// tint override on the first slot) for the tray.
    fn rig_state_two_skins() -> RigStudioState {
        use editor_model::slots::{Skin, SkinEntry};
        let mut state = rig_state(false);
        let mut extra = Skin::new(StableId::new("skin_b"), "Dorado".to_owned());
        let first_slot = state
            .definitions
            .first()
            .expect("definition")
            .slot_rig
            .slots
            .first()
            .expect("slot")
            .id
            .clone();
        let attachment = state
            .definitions
            .first()
            .expect("definition")
            .slot_rig
            .skins
            .first()
            .expect("default skin")
            .entry(&first_slot)
            .and_then(|entry| entry.attachment.clone())
            .expect("default entry attachment");
        let mut entry = SkinEntry::showing(attachment);
        entry.tint = Some(editor_model::document::Color {
            r: 1.0,
            g: 0.84,
            b: 0.0,
            a: 1.0,
        });
        extra.set_entry(first_slot, entry);
        state
            .definitions
            .first_mut()
            .expect("definition")
            .slot_rig
            .add_skin(extra)
            .expect("add skin_b");
        state.refresh_compat_view();
        state.validate().expect("two-skin fixture valid");
        state
    }

    fn toggle_button(app: &mut App, piel: bool) -> Entity {
        let world = app.world_mut();
        let mut query = world.query::<(&RigButton, Entity)>();
        query
            .iter(world)
            .find(|(b, _)| {
                (piel && matches!(b, RigButton::TogglePiel))
                    || (!piel && matches!(b, RigButton::ToggleHuesos))
            })
            .map(|(_, e)| e)
            .unwrap_or_else(|| panic!("no toggle button (piel={piel})"))
    }

    fn skin_tray_button(app: &mut App, skin_id: &str) -> Entity {
        let world = app.world_mut();
        let mut query = world.query::<(&RigButton, Entity)>();
        query
            .iter(world)
            .find(|(b, _)| matches!(b, RigButton::Skin(id) if id == skin_id))
            .map(|(_, e)| e)
            .unwrap_or_else(|| panic!("no skin tray button for {skin_id}"))
    }

    /// Live backdrop: `(skin entities, marker entities)`
    /// of the materialized runtime (`None` = not spawned).
    fn live_piel_and_markers(app: &mut App) -> Option<(Vec<Entity>, Vec<Entity>)> {
        let world = app.world_mut();
        let preview = world.get_resource::<RigPreviewState>()?;
        let runtime = preview.runtime.as_ref()?;
        let mut piel: Vec<Entity> = Vec::new();
        for live in runtime.instances.values() {
            if let Some(entity) = live.skinned_mesh {
                piel.push(entity);
            }
            piel.extend(live.slots.slots.values().copied());
        }
        let mut markers: Vec<Entity> = Vec::new();
        let mut query = world.query::<(&Name, Entity)>();
        for (name, entity) in query.iter(world) {
            if name.as_str().starts_with("RigBoneMarker") {
                markers.push(entity);
            }
        }
        Some((piel, markers))
    }

    fn vis_of(app: &App, entity: Entity) -> Visibility {
        app.world()
            .get::<Visibility>(entity)
            .copied()
            .unwrap_or(Visibility::Visible)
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

    // ─── TASK-825 (E4-02 R07) live-window obligations ──────
    // UI-R16 (Piel), UI-R17 (Huesos) and the tray over the
    // materialized representation (`SyncRigLive` →
    // `sync_rig_studio`), plus the no-rig negative. These
    // drive the real buttons/arrows of the panel; pixel
    // capture is the Xvfb pass layered on top.

    #[test]
    fn piel_toggle_hides_skin_keeps_points_and_document() {
        let (mut app, _fixture) = rigging_app("piel", false);
        app.update();
        let (piel, markers) =
            live_piel_and_markers(&mut app).expect("live runtime materialized on entering Rigging");
        assert!(!piel.is_empty(), "skin pieces + mesh spawned");
        assert!(
            markers.len() >= 10,
            "bone markers spawned: {}",
            markers.len()
        );
        assert!(
            piel.iter().all(|e| vis_of(&app, *e) == Visibility::Visible),
            "skin visible by default"
        );
        assert!(
            markers
                .iter()
                .all(|e| vis_of(&app, *e) == Visibility::Visible),
            "bones visible by default"
        );
        let rev_before = current_rig_revision(&app.world().resource::<crate::studio::Studio>().doc);
        let active_before = active_skin_id(&doc_state(&app));

        let toggle = toggle_button(&mut app, true);
        click_entity(&mut app, toggle);
        app.update();
        app.update();
        assert!(app.world().resource::<RiggingState>().piel_oculta);
        let (piel2, markers2) = live_piel_and_markers(&mut app).expect("runtime remains");
        assert!(
            piel2.iter().all(|e| vis_of(&app, *e) == Visibility::Hidden),
            "UI-R16: skin hidden in the representation"
        );
        assert!(
            markers2
                .iter()
                .all(|e| vis_of(&app, *e) == Visibility::Visible),
            "UI-R16: editable points stay visible"
        );
        assert_eq!(
            current_rig_revision(&app.world().resource::<crate::studio::Studio>().doc),
            rev_before,
            "hiding the skin is view state: document revision untouched"
        );
        assert_eq!(active_skin_id(&doc_state(&app)), active_before);
        let skin_line = label_text(&mut app, RigLabel::Skin);
        assert!(skin_line.contains("oculta"), "skin line: {skin_line}");

        let toggle_again = toggle_button(&mut app, true);
        click_entity(&mut app, toggle_again);
        app.update();
        app.update();
        let (piel3, _) = live_piel_and_markers(&mut app).expect("runtime remains");
        assert!(
            piel3
                .iter()
                .all(|e| vis_of(&app, *e) == Visibility::Visible),
            "skin shown again"
        );
        assert_eq!(
            current_rig_revision(&app.world().resource::<crate::studio::Studio>().doc),
            rev_before
        );
    }

    #[test]
    fn skin_tray_switches_skin_doc_envelope_live_and_saved() {
        let fixture = rig_state_two_skins();
        let (mut app, _state) = rigging_app_with("bandeja", fixture.clone());
        app.update();
        let tray_default = skin_tray_button(&mut app, "skin_default");
        let tray_b = skin_tray_button(&mut app, "skin_b");
        assert_ne!(tray_default, tray_b, "two tray rows");
        let (piel_before, _) =
            live_piel_and_markers(&mut app).expect("live runtime with default skin");
        assert!(piel_before.len() > 2, "default skin shows many pieces");

        let tray_b_again = skin_tray_button(&mut app, "skin_b");
        click_entity(&mut app, tray_b_again);
        app.update();
        app.update();
        app.update();
        let state = doc_state(&app);
        assert_eq!(active_skin_id(&state), "skin_b", "document skin switched");
        let studio = app.world().resource::<crate::studio::Studio>();
        let encoded: RigStudioState =
            serde_json::from_value(studio.json["rig_studio"].clone()).expect("json rig");
        assert_eq!(active_skin_id(&encoded), "skin_b", "envelope JSON coherent");
        assert_eq!(rig_revision(&encoded), rig_revision(&state));
        // Representation: live slot spawn evaluated under skin_b.
        let live_skin = {
            let preview = app
                .world()
                .get_resource::<RigPreviewState>()
                .expect("preview state");
            let runtime = preview.runtime.as_ref().expect("live runtime");
            let (_, inst) = state.selected_pair().unwrap();
            runtime
                .get(&inst.id)
                .expect("selected instance live")
                .slots
                .skin_id
                .as_str()
                .to_owned()
        };
        assert_eq!(
            live_skin, "skin_b",
            "representation reskinned with document"
        );
        let skin_line = label_text(&mut app, RigLabel::Skin);
        assert!(skin_line.contains("skin_b"), "skin line: {skin_line}");
        // Persistence: the saved envelope reopens with skin_b.
        let (_dir, path) = scene_file("bandeja-save", Some(&state));
        let saved = app.world().resource::<crate::studio::Studio>().json.clone();
        fs::write(&path, saved.to_string()).unwrap();
        let reopened = crate::studio::Studio::read(&path).unwrap();
        let reopened_state = reopened.doc.rig_studio().expect("reopened rig");
        assert_eq!(
            active_skin_id(&reopened_state),
            "skin_b",
            "skin survives save/reopen"
        );
    }

    #[test]
    fn huesos_gesture_blocks_invisible_edit_and_list_select_reshows() {
        let (mut app, fixture) = rigging_app("huesos", false);
        let other_bone = bone_ids(&fixture)
            .into_iter()
            .find(|id| id != "chest")
            .expect("a second biped bone");
        app.update();
        let chest = bone_row(&mut app, "chest");
        click_entity(&mut app, chest);
        app.update();
        let (_, markers) = live_piel_and_markers(&mut app).expect("live runtime");
        assert!(
            markers
                .iter()
                .all(|e| vis_of(&app, *e) == Visibility::Visible),
            "bones visible initially"
        );

        let toggle = toggle_button(&mut app, false);
        click_entity(&mut app, toggle);
        app.update();
        app.update();
        assert!(app.world().resource::<RiggingState>().huesos_ocultos);
        let (piel_hidden_bones, markers_hidden) =
            live_piel_and_markers(&mut app).expect("runtime remains");
        assert!(
            markers_hidden
                .iter()
                .all(|e| vis_of(&app, *e) == Visibility::Hidden),
            "UI-R17: bone markers hidden"
        );
        assert!(
            piel_hidden_bones
                .iter()
                .all(|e| vis_of(&app, *e) == Visibility::Visible),
            "UI-R17: skin stays visible with bones hidden"
        );
        let rev_before = current_rig_revision(&app.world().resource::<crate::studio::Studio>().doc);
        tap_key(&mut app, KeyCode::ArrowRight);
        app.update();
        let panel_error = app.world().resource::<RiggingState>().error.clone();
        assert!(
            panel_error.contains("Huesos ocultos"),
            "invisible edit refused: {panel_error}"
        );
        assert_eq!(
            current_rig_revision(&app.world().resource::<crate::studio::Studio>().doc),
            rev_before,
            "blocked edit mutates nothing"
        );
        assert_eq!(chest_rotation(&doc_state(&app)), None);

        let spine = bone_row(&mut app, &other_bone);
        click_entity(&mut app, spine);
        app.update();
        app.update();
        assert!(
            !app.world().resource::<RiggingState>().huesos_ocultos,
            "list selection re-shows bones"
        );
        let (_, markers_back) = live_piel_and_markers(&mut app).expect("runtime remains");
        assert!(
            markers_back
                .iter()
                .all(|e| vis_of(&app, *e) == Visibility::Visible),
            "markers visible again after selection"
        );
        tap_key(&mut app, KeyCode::ArrowRight);
        app.update();
        assert!(
            current_rig_revision(&app.world().resource::<crate::studio::Studio>().doc)
                != rev_before,
            "editing works again once bones are back"
        );
    }

    #[test]
    fn no_rig_piel_huesos_negative_errors_and_spawns_nothing() {
        let (_, path) = scene_file("sinrig825", None);
        let mut app = rig_app(&path);
        app.update();
        tap_key(&mut app, KeyCode::Digit4);
        app.update();
        app.update();
        let json_before = app.world().resource::<crate::studio::Studio>().json.clone();
        let piel_toggle = toggle_button(&mut app, true);
        click_entity(&mut app, piel_toggle);
        app.update();
        let error1 = app.world().resource::<RiggingState>().error.clone();
        assert!(error1.contains("Sin rig"), "piel sin rig: {error1}");
        assert!(!app.world().resource::<RiggingState>().piel_oculta);
        let huesos_toggle = toggle_button(&mut app, false);
        click_entity(&mut app, huesos_toggle);
        app.update();
        let error2 = app.world().resource::<RiggingState>().error.clone();
        assert!(error2.contains("Sin rig"), "huesos sin rig: {error2}");
        assert!(!app.world().resource::<RiggingState>().huesos_ocultos);
        assert!(
            app.world().get_resource::<RigPreviewState>().is_none(),
            "no live representation materialized without a rig"
        );
        {
            let world = app.world_mut();
            let mut query = world.query::<&editor_bevy::rig::RigRoot>();
            assert_eq!(query.iter(world).count(), 0, "no RigRoot spawned");
        }
        assert_eq!(
            app.world().resource::<crate::studio::Studio>().json,
            json_before,
            "negative path mutates nothing"
        );
        assert!(live_piel_and_markers(&mut app).is_none());
    }

    #[test]
    fn live_skin_follows_posed_body_in_representation() {
        let (mut app, fixture) = rigging_app("sigue", false);
        app.update();
        app.update();
        let rest_hand = fixture
            .world_positions(None)
            .unwrap()
            .get(&sid("hand_right"))
            .copied()
            .unwrap();
        // Every live slot piece at rest: (entity, bone id,
        // world translation). The posed chest must carry
        // its descendant pieces with it.
        let (slots_at_rest, hand_bone_entity, root_entity, skinned_entity) = {
            let preview = app
                .world()
                .get_resource::<RigPreviewState>()
                .expect("preview state");
            let runtime = preview.runtime.as_ref().expect("live runtime");
            let state = doc_state(&app);
            let (_, inst) = state.selected_pair().unwrap();
            let live = runtime.get(&inst.id).expect("selected live");
            let mut slots: Vec<(Entity, String, Vec3)> = Vec::new();
            for entity in live.slots.slots.values().copied() {
                let bone_id = app
                    .world()
                    .get::<editor_bevy::slots::RigSlot>(entity)
                    .map(|s| s.bone_id.as_str().to_owned())
                    .unwrap_or_default();
                let at = app
                    .world()
                    .get::<GlobalTransform>(entity)
                    .expect("slot global at rest")
                    .translation();
                slots.push((entity, bone_id, at));
            }
            assert!(!slots.is_empty(), "live slot pieces at rest");
            (
                slots,
                live.rig.bones[&sid("hand_right")],
                live.rig.root,
                live.skinned_mesh.expect("skinned mesh entity"),
            )
        };
        // The skin rides the rig root (TASK-825 parenting).
        assert_eq!(
            app.world()
                .get::<ChildOf>(skinned_entity)
                .map(|c| c.parent()),
            Some(root_entity),
            "skinned mesh parented under RigRoot"
        );

        let chest = bone_row(&mut app, "chest");
        click_entity(&mut app, chest);
        app.update();
        for _ in 0..10 {
            tap_key(&mut app, KeyCode::ArrowRight);
        }
        app.update();
        app.update();
        let state = doc_state(&app);
        // Bone entity world matches the pure FK oracle (root
        // at identity for instance 0) and moved from rest.
        let hand_global = app
            .world()
            .get::<GlobalTransform>(hand_bone_entity)
            .expect("hand bone global")
            .translation();
        let expected = state
            .world_positions(None)
            .unwrap()
            .get(&sid("hand_right"))
            .copied()
            .unwrap();
        // FK oracle + presentación de la raíz en esta
        // ventana (`RIG_LIVE_ROOT_Y`, solo traslación).
        assert!(
            (hand_global.x - expected.x).abs() < 1e-3
                && (hand_global.y - (expected.y + RIG_LIVE_ROOT_Y)).abs() < 1e-3,
            "live hand bone ({:.2}, {:.2}) vs FK oracle ({:.2}, {:.2}) + root offset",
            hand_global.x,
            hand_global.y,
            expected.x,
            expected.y
        );
        let moved =
            ((expected.x - rest_hand.x).powi(2) + (expected.y - rest_hand.y).powi(2)).sqrt();
        assert!(moved > 0.01, "hand anchor moved {moved}");
        // And the visible skin pieces followed the body:
        // at least one piece moved, and a piece anchored
        // to the hand chain (when the skin carries one)
        // moved with it.
        let mut max_slot_dist = 0.0f32;
        let mut hand_slot_dist: Option<f32> = None;
        for (entity, bone_id, at_rest) in &slots_at_rest {
            let now = app
                .world()
                .get::<GlobalTransform>(*entity)
                .expect("slot global after pose")
                .translation();
            let dist = now.distance(*at_rest);
            max_slot_dist = max_slot_dist.max(dist);
            if bone_id == "hand_right" {
                hand_slot_dist = Some(dist);
            }
        }
        assert!(
            max_slot_dist > 0.01,
            "a skin piece follows the posed body (max move {max_slot_dist})"
        );
        if let Some(dist) = hand_slot_dist {
            assert!(dist > 0.01, "hand-anchored piece follows: {dist}");
        }
    }
}
