//! Positional sensor producer (TASK-161, spike TASK-149 §4.5).
//!
//! Bevy system `update_positional_sensors` runs in Play (before
//! `dispatch_dirty_bindings`) and in Edit (after `rebuild_preview_world`,
//! before `apply_actuator_outputs_in_preview`). Each frame it:
//!
//! 1. builds the candidate list `(entity_bits, effective_name, AABB)` from
//!    `Transform` + `Sprite`/`Anchor`/`Name` (effective name = Bevy `Name`,
//!    which spawn now seeds from `editor.Name` or falls back to
//!    `Entity.name`);
//! 2. for every binding and every `sensor.collision` / `sensor.proximity`
//!    node of its graph, computes the value (spike §4.3/§4.4) and stores it
//!    in the [`PositionalSensorSnapshot`] resource keyed by
//!    `(entity_bits, node_id)` — rebuilt every frame, so respawns cannot
//!    leak stale entries;
//! 3. decides "active" (collision: value > 0.5; proximity: the downstream
//!    `controller.compare` if wired, else "has a matched target") and, on
//!    the 0→1 edge only, triggers `SensorEvent` via `Commands` — the
//!    existing `mark_bindings_dirty` observer then bumps the binding
//!    version and pushes the activation-ring entry in the same frame.
//!    Non-dirty bindings are never re-evaluated (idle-skip intact).
//!
//! Geometry is shared by both sensors: size from
//! `preview_runtime::sprite_world_size` (custom_size → clip rect → image
//! size → 100×100 quad fallback), offset by `Anchor`, half-extents
//! conservatively expanded by rotation. Entities without a `Sprite` are
//! a 0×0 point at their translation (spike §4.2 case 4).
//!
//! Evaluators stay thin readers: `evaluate_logic_binding_with_sensors`
//! (logic_evaluator.rs) overlays the snapshot value for positional sensor
//! nodes; without a snapshot they emit the inert defaults (0.0 / MAX).

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy::sprite::Anchor;
use editor_model::logic_graph::{LogicGraphAsset, NodeId};

use crate::bevy_logic_binding::LogicBinding;
use crate::logic_evaluator::PortValue;
use crate::preview_runtime::sprite_world_size;
use crate::sensor_event::SensorEvent;
use crate::sensor_state_cache::SensorStateCache;

/// Axis-aligned bounding box in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl Aabb {
    pub fn new(center_x: f32, center_y: f32, half_x: f32, half_y: f32) -> Self {
        Self {
            min_x: center_x - half_x,
            min_y: center_y - half_y,
            max_x: center_x + half_x,
            max_y: center_y + half_y,
        }
    }
}

/// Inclusive-edge overlap: touching AABBs count as colliding (spike §4.3).
pub fn aabb_overlap(a: &Aabb, b: &Aabb) -> bool {
    a.min_x <= b.max_x && b.min_x <= a.max_x && a.min_y <= b.max_y && b.min_y <= a.max_y
}

/// Edge-to-edge gap: 0.0 touching/overlapping, hypotenuse of the per-axis
/// gaps when separated on both axes (spike §4.4).
pub fn aabb_gap(a: &Aabb, b: &Aabb) -> f32 {
    let dx = (b.min_x - a.max_x).max(a.min_x - b.max_x).max(0.0);
    let dy = (b.min_y - a.max_y).max(a.min_y - b.max_y).max(0.0);
    dx.hypot(dy)
}

/// AABB from raw parts. `anchor_offset` is the Bevy `Anchor.0` value as
/// spawned by this editor (Center = (0,0), TopLeft = (-0.5,0.5)): the box
/// center is `translation - anchor_offset * size`. Rotation expands the
/// half-extents conservatively: hx' = |cos θ|·hx + |sin θ|·hy, likewise hy'.
pub fn aabb_from_parts(
    translation: (f32, f32),
    size: (f32, f32),
    anchor_offset: (f32, f32),
    rotation_z: f32,
) -> Aabb {
    let center_x = translation.0 - anchor_offset.0 * size.0;
    let center_y = translation.1 - anchor_offset.1 * size.1;
    let (hx, hy) = (size.0.abs() / 2.0, size.1.abs() / 2.0);
    let (sin, cos) = rotation_z.sin_cos();
    let ex = cos.abs() * hx + sin.abs() * hy;
    let ey = sin.abs() * hx + cos.abs() * hy;
    Aabb::new(center_x, center_y, ex, ey)
}

/// Effective-name match for `target_tag` (spike §4.1): ASCII
/// case-insensitive after trimming both sides. Empty/absent tag never
/// matches (fail-closed inert).
pub fn names_match(target_tag: &str, effective_name: &str) -> bool {
    let tag = target_tag.trim();
    if tag.is_empty() {
        return false;
    }
    tag.eq_ignore_ascii_case(effective_name.trim())
}

/// One entity taking part in sensor matching this frame.
#[derive(Debug, Clone)]
pub struct SensorCandidate {
    pub entity_bits: u64,
    pub effective_name: String,
    pub aabb: Aabb,
}

/// `controller.compare` semantics shared with `CompareEvaluator`.
pub fn compare_applies(operator: &str, value: f32, threshold: f32) -> bool {
    match operator {
        "greater_than" => value > threshold,
        "less_than" => value < threshold,
        "equals" => (value - threshold).abs() < f32::EPSILON,
        _ => false,
    }
}

/// Compute one positional sensor value against the candidate list.
/// Returns `(value, has_matched_target)`: collision is 1.0/0.0, proximity
/// is the minimum gap or `f32::MAX` without a matched target. The owner
/// never matches itself; multiple matches are any/minimum.
pub fn compute_sensor_value(
    is_collision: bool,
    owner_bits: u64,
    owner: &Aabb,
    target_tag: &str,
    candidates: &[SensorCandidate],
) -> (f32, bool) {
    let tag = target_tag.trim();
    if tag.is_empty() {
        return if is_collision {
            (0.0, false)
        } else {
            (f32::MAX, false)
        };
    }
    let matched: Vec<SensorCandidate> = candidates
        .iter()
        .filter(|c| {
            c.entity_bits != owner_bits && c.effective_name.trim().eq_ignore_ascii_case(tag)
        })
        .cloned()
        .collect();
    compute_sensor_value_among(is_collision, owner_bits, owner, &matched)
}

/// Same computation restricted to already-matched candidates (the
/// producer groups candidates by normalized name once per frame, so a
/// sensor only scans its matched set — spike §4.5 cost bound).
pub fn compute_sensor_value_among(
    is_collision: bool,
    owner_bits: u64,
    owner: &Aabb,
    matched: &[SensorCandidate],
) -> (f32, bool) {
    let mut has_target = false;
    let mut best_gap = f32::MAX;
    for cand in matched {
        if cand.entity_bits == owner_bits {
            continue;
        }
        has_target = true;
        if is_collision {
            if aabb_overlap(owner, &cand.aabb) {
                return (1.0, true);
            }
        } else {
            let gap = aabb_gap(owner, &cand.aabb);
            if gap == 0.0 {
                return (0.0, true);
            }
            if gap < best_gap {
                best_gap = gap;
            }
        }
    }
    if is_collision {
        (0.0, has_target)
    } else if has_target {
        (best_gap, true)
    } else {
        (f32::MAX, false)
    }
}

/// Group candidates by normalized effective name (trimmed, ASCII
/// lowercased) for per-frame producer lookups.
pub fn group_candidates(candidates: &[SensorCandidate]) -> HashMap<String, Vec<SensorCandidate>> {
    let mut groups: HashMap<String, Vec<SensorCandidate>> = HashMap::new();
    for cand in candidates {
        let key = cand.effective_name.trim().to_ascii_lowercase();
        groups.entry(key).or_default().push(cand.clone());
    }
    groups
}

// ─────────────────────────────────────────────────────────────────────────────
// Snapshot resource
// ─────────────────────────────────────────────────────────────────────────────

/// Per-frame positional sensor values keyed by `(entity_bits, node_id)`.
/// Rebuilt by the producer every frame; evaluators read it via
/// `evaluate_logic_binding_with_sensors`. No entry = no snapshot =
/// evaluator inert defaults (0.0 collision, `f32::MAX` proximity).
#[derive(Resource, Debug, Default)]
pub struct PositionalSensorSnapshot {
    values: HashMap<(u64, NodeId), f32>,
}

impl PositionalSensorSnapshot {
    pub fn get(&self, entity_bits: u64, node_id: &NodeId) -> Option<f32> {
        self.values.get(&(entity_bits, node_id.clone())).copied()
    }

    pub fn set(&mut self, entity_bits: u64, node_id: NodeId, value: f32) {
        self.values.insert((entity_bits, node_id), value);
    }

    pub fn clear(&mut self) {
        self.values.clear();
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Downstream compare discovery (proximity "active" decision)
// ─────────────────────────────────────────────────────────────────────────────

/// Follow the sensor node's output edge to a downstream
/// `controller.compare`, if any, and decide whether `value` fires it
/// (same operator/threshold semantics as `CompareEvaluator`). Without a
/// compare, proximity is active when a target matched; collision is
/// active above 0.5.
pub fn sensor_is_active(
    asset: &LogicGraphAsset,
    sensor_node: &editor_model::logic_graph::LogicNode,
    value: f32,
    has_target: bool,
) -> bool {
    let is_collision = sensor_node.node_type_id.as_str() == "sensor.collision";
    if is_collision {
        return value > 0.5;
    }
    for edge in &asset.edges {
        if edge.from_node != sensor_node.node_id {
            continue;
        }
        let Some(target) = asset.nodes.iter().find(|n| n.node_id == edge.to_node) else {
            continue;
        };
        if target.node_type_id.as_str() != "controller.compare" {
            continue;
        }
        let operator = target
            .field_values
            .get("operator")
            .and_then(|v| v.as_str())
            .unwrap_or("greater_than");
        let threshold = target
            .field_values
            .get("threshold")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32;
        return compare_applies(operator, value, threshold);
    }
    has_target
}

// ─────────────────────────────────────────────────────────────────────────────
// Producer system
// ─────────────────────────────────────────────────────────────────────────────

/// Build the candidate list for one frame from the world queries. Entities
/// need a `Transform` to take part; `Sprite` + `Anchor` + `Name` are
/// optional (no sprite = 0×0 point, no name = empty effective name).
#[allow(clippy::type_complexity)]
pub fn build_candidates(
    entities: &Query<(
        Entity,
        &Transform,
        Option<&Sprite>,
        Option<&Name>,
        Option<&Anchor>,
    )>,
    images: Option<&Assets<Image>>,
) -> Vec<SensorCandidate> {
    entities
        .iter()
        .map(|(entity, transform, sprite, name, anchor)| {
            let size = match sprite {
                Some(sprite) => {
                    let image = images.and_then(|imgs| imgs.get(&sprite.image));
                    sprite_world_size(transform, sprite, image)
                }
                None => Vec2::ZERO,
            };
            let anchor_offset = anchor.map(|a| (a.0.x, a.0.y)).unwrap_or((0.0, 0.0));
            let (_, _, rotation_z) = transform.rotation.to_euler(EulerRot::ZXY);
            SensorCandidate {
                entity_bits: entity.to_bits(),
                effective_name: name.map(|n| n.as_str().to_string()).unwrap_or_default(),
                aabb: aabb_from_parts(
                    (transform.translation.x, transform.translation.y),
                    (size.x, size.y),
                    anchor_offset,
                    rotation_z,
                ),
            }
        })
        .collect()
}

/// Positional sensor producer (TASK-161). Runs in Play before
/// `dispatch_dirty_bindings` and in Edit after `rebuild_preview_world`
/// before `apply_actuator_outputs_in_preview`. Writes the snapshot and
/// fires `SensorEvent` only on the 0→1 edge; prunes `SensorStateCache`
/// to live entities (the leak spike §3.5 flagged).
#[allow(clippy::type_complexity)]
pub fn update_positional_sensors(
    mut commands: Commands,
    bindings: Query<(Entity, &LogicBinding)>,
    entities: Query<(
        Entity,
        &Transform,
        Option<&Sprite>,
        Option<&Name>,
        Option<&Anchor>,
    )>,
    images: Option<Res<Assets<Image>>>,
    mut snapshot: ResMut<PositionalSensorSnapshot>,
    mut cache: Option<ResMut<SensorStateCache>>,
) {
    use crate::logic_evaluator::get_logic_graph_asset;

    let candidates = build_candidates(&entities, images.as_deref());
    let groups = group_candidates(&candidates);
    let live_bits: HashSet<u64> = candidates.iter().map(|c| c.entity_bits).collect();
    snapshot.clear();

    for (entity, binding) in bindings.iter() {
        let entity_bits = entity.to_bits();
        let Some(owner) = candidates.iter().find(|c| c.entity_bits == entity_bits) else {
            continue;
        };
        let Some(asset) = get_logic_graph_asset(&binding.asset_id) else {
            continue;
        };
        for node in &asset.nodes {
            let is_collision = match node.node_type_id.as_str() {
                "sensor.collision" => true,
                "sensor.proximity" => false,
                _ => continue,
            };
            let target_tag = node
                .field_values
                .get("target_tag")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            // Fail-closed: an empty tag matches nothing, not even unnamed
            // candidates (grouped under "").
            let tag = target_tag.trim();
            let matched = if tag.is_empty() {
                &[][..]
            } else {
                groups
                    .get(&tag.to_ascii_lowercase())
                    .map(|v| v.as_slice())
                    .unwrap_or(&[])
            };
            let (value, has_target) =
                compute_sensor_value_among(is_collision, entity_bits, &owner.aabb, matched);
            snapshot.set(entity_bits, node.node_id.clone(), value);
            let active = sensor_is_active(&asset, node, value, has_target);
            let prev = cache
                .as_deref()
                .map(|c| c.get_previous(entity_bits, &node.node_id))
                .unwrap_or(false);
            if SensorStateCache::was_edge_fire(prev, active) {
                commands.trigger(SensorEvent {
                    entity_bits,
                    node_id: node.node_id.clone(),
                    payload: Some(PortValue::Float(value)),
                });
            }
            if let Some(cache) = cache.as_deref_mut() {
                cache.update(entity_bits, node.node_id.clone(), active);
            }
        }
    }

    if let Some(cache) = cache.as_deref_mut() {
        cache.retain_entities(&live_bits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_model::logic_graph::{LogicEdge, LogicNode, LogicNodeRole, NodeTypeId, PortId};

    fn cand(bits: u64, name: &str, aabb: Aabb) -> SensorCandidate {
        SensorCandidate {
            entity_bits: bits,
            effective_name: name.to_string(),
            aabb,
        }
    }

    fn box_at(cx: f32, cy: f32, size: f32) -> Aabb {
        Aabb::new(cx, cy, size / 2.0, size / 2.0)
    }

    #[test]
    fn overlap_is_inclusive_of_touching_edges() {
        let a = box_at(0.0, 0.0, 100.0);
        let touching = box_at(100.0, 0.0, 100.0); // shares the x=50 edge
        let separated = box_at(100.5, 0.0, 100.0);
        assert!(aabb_overlap(&a, &touching));
        assert!(!aabb_overlap(&a, &separated));
        assert_eq!(aabb_gap(&a, &touching), 0.0);
    }

    #[test]
    fn gap_is_edge_to_edge_hypotenuse() {
        let a = box_at(0.0, 0.0, 10.0);
        let b = box_at(13.0, 14.0, 10.0); // dx gap 3, dy gap 4
        assert_eq!(aabb_gap(&a, &b), 5.0);
        let c = box_at(13.0, 0.0, 10.0); // dx gap 3 only
        assert_eq!(aabb_gap(&a, &c), 3.0);
    }

    #[test]
    fn names_match_trim_and_ascii_case_insensitive() {
        assert!(names_match("player", "Player"));
        assert!(names_match(" PLAYER ", "player"));
        assert!(names_match("player", "  Player\t"));
        assert!(!names_match("", "Player"));
        assert!(!names_match("   ", "Player"));
        assert!(!names_match("hazard", "Player"));
        assert!(!names_match("player", ""));
    }

    #[test]
    fn aabb_anchor_offset_shifts_center() {
        // TopLeft anchor (spawn convention (-0.5, 0.5)): translation is the
        // top-left corner, box extends right and down from it.
        let aabb = aabb_from_parts((0.0, 0.0), (100.0, 50.0), (-0.5, 0.5), 0.0);
        assert_eq!(aabb.min_x, 0.0);
        assert_eq!(aabb.max_x, 100.0);
        assert_eq!(aabb.min_y, -50.0);
        assert_eq!(aabb.max_y, 0.0);
        // Center anchor: no shift.
        let centered = aabb_from_parts((10.0, 20.0), (100.0, 50.0), (0.0, 0.0), 0.0);
        assert_eq!((centered.min_x, centered.min_y), (-40.0, -5.0));
    }

    #[test]
    fn aabb_rotation_expands_half_extents_conservatively() {
        let rotated = aabb_from_parts(
            (0.0, 0.0),
            (100.0, 50.0),
            (0.0, 0.0),
            std::f32::consts::FRAC_PI_2,
        );
        // 90°: extents swap.
        assert!((rotated.max_x - 25.0).abs() < 1e-4, "{rotated:?}");
        assert!((rotated.max_y - 50.0).abs() < 1e-4, "{rotated:?}");
    }

    #[test]
    fn collision_value_overlap_any_and_owner_excluded() {
        let owner = box_at(0.0, 0.0, 10.0);
        let candidates = vec![
            cand(1, "Coin", box_at(0.0, 0.0, 10.0)), // owner itself, would match
            cand(2, "Player", box_at(100.0, 0.0, 10.0)),
            cand(3, "Player", box_at(5.0, 0.0, 10.0)), // second match overlaps
        ];
        assert_eq!(
            compute_sensor_value(true, 1, &owner, "player", &candidates),
            (1.0, true)
        );
        assert_eq!(
            compute_sensor_value(true, 1, &owner, "hazard", &candidates),
            (0.0, false)
        );
        assert_eq!(
            compute_sensor_value(true, 1, &owner, "", &candidates),
            (0.0, false)
        );
        // Owner-only match is excluded even when names align.
        assert_eq!(
            compute_sensor_value(true, 1, &owner, "coin", &candidates),
            (0.0, false)
        );
    }

    #[test]
    fn proximity_value_is_min_gap_or_max_without_target() {
        let owner = box_at(0.0, 0.0, 10.0);
        let candidates = vec![
            cand(2, "Player", box_at(13.0, 0.0, 10.0)), // gap 3
            cand(3, "Player", box_at(11.0, 0.0, 10.0)), // gap 1 (minimum)
            cand(4, "Coin", box_at(6.0, 0.0, 10.0)),    // closer but unmatched
        ];
        assert_eq!(
            compute_sensor_value(false, 1, &owner, "player", &candidates),
            (1.0, true)
        );
        assert_eq!(
            compute_sensor_value(false, 1, &owner, "hazard", &candidates),
            (f32::MAX, false)
        );
        // Touching matched target: gap 0.0, and collision ⟺ proximity==0.
        let touching = vec![cand(2, "Player", box_at(10.0, 0.0, 10.0))];
        assert_eq!(
            compute_sensor_value(false, 1, &owner, "player", &touching),
            (0.0, true)
        );
        assert_eq!(
            compute_sensor_value(true, 1, &owner, "player", &touching),
            (1.0, true)
        );
    }

    fn node(id: &str, role: LogicNodeRole, ty: &str, fields: serde_json::Value) -> LogicNode {
        LogicNode {
            node_id: NodeId::new(id),
            role,
            node_type_id: NodeTypeId::new(ty),
            field_values: fields,
            controller_id: None,
        }
    }

    #[test]
    fn sensor_is_active_uses_downstream_compare_strictly() {
        let sensor = node(
            "s",
            LogicNodeRole::Sensor,
            "sensor.proximity",
            serde_json::json!({ "target_tag": "player" }),
        );
        let compare = node(
            "c",
            LogicNodeRole::Controller,
            "controller.compare",
            serde_json::json!({ "operator": "less_than", "threshold": 2.0 }),
        );
        let asset = LogicGraphAsset {
            asset_id: "test/active".to_string(),
            logical_path: "test/active".to_string(),
            version: 1,
            builtin: false,
            nodes: vec![sensor.clone(), compare],
            edges: vec![LogicEdge {
                from_node: NodeId::new("s"),
                from_port: PortId::new("distance"),
                to_node: NodeId::new("c"),
                to_port: PortId::new("a"),
            }],
            extension_data: std::collections::BTreeMap::new(),
        };
        assert!(sensor_is_active(&asset, &sensor, 1.0, true));
        assert!(
            !sensor_is_active(&asset, &sensor, 2.0, true),
            "gap == threshold must not fire"
        );
        assert!(!sensor_is_active(&asset, &sensor, f32::MAX, false));
        // No compare downstream: active iff a target matched.
        let bare = LogicGraphAsset {
            edges: vec![],
            ..asset.clone()
        };
        assert!(sensor_is_active(&bare, &sensor, 123.0, true));
        assert!(!sensor_is_active(&bare, &sensor, f32::MAX, false));
    }

    fn proximity_chain_asset(asset_id: &str) -> LogicGraphAsset {
        LogicGraphAsset {
            asset_id: asset_id.to_string(),
            logical_path: asset_id.to_string(),
            version: 1,
            builtin: false,
            nodes: vec![
                node(
                    "sensor_prox",
                    LogicNodeRole::Sensor,
                    "sensor.proximity",
                    // Legacy distance field present on purpose: must be ignored.
                    serde_json::json!({ "target_tag": "player", "distance": 999.0 }),
                ),
                node(
                    "ctrl_compare",
                    LogicNodeRole::Controller,
                    "controller.compare",
                    serde_json::json!({ "operator": "less_than", "threshold": 2.0 }),
                ),
                node(
                    "actuator_signal",
                    LogicNodeRole::Actuator,
                    "actuator.emit_signal",
                    serde_json::json!({ "signal_id": "player_nearby" }),
                ),
            ],
            edges: vec![
                LogicEdge {
                    from_node: NodeId::new("sensor_prox"),
                    from_port: PortId::new("distance"),
                    to_node: NodeId::new("ctrl_compare"),
                    to_port: PortId::new("a"),
                },
                LogicEdge {
                    from_node: NodeId::new("ctrl_compare"),
                    from_port: PortId::new("result"),
                    to_node: NodeId::new("actuator_signal"),
                    to_port: PortId::new("trigger"),
                },
            ],
            extension_data: std::collections::BTreeMap::new(),
        }
    }

    #[test]
    fn snapshot_overlay_gives_each_owner_its_own_value() {
        use crate::actuator_bus::drain_actuator_outputs;
        use crate::logic_evaluator::{evaluate_logic_binding_with_sensors, register_logic_graph};

        crate::actuator_bus::test_helpers::install_fresh_session();
        register_logic_graph(proximity_chain_asset("test/t161-two-owners"));
        let _ = drain_actuator_outputs();

        let mut snapshot = PositionalSensorSnapshot::default();
        snapshot.set(111, NodeId::new("sensor_prox"), 1.0); // owner A: within 2px
        snapshot.set(222, NodeId::new("sensor_prox"), 5.0); // owner B: outside

        evaluate_logic_binding_with_sensors("test/t161-two-owners", 1, 111, Some(&snapshot))
            .unwrap();
        let out_a = drain_actuator_outputs();
        assert_eq!(
            out_a.len(),
            1,
            "owner A inside threshold must emit: {out_a:?}"
        );
        assert_eq!(out_a[0].field, "player_nearby");
        assert_eq!(out_a[0].entity_bits, 111);

        evaluate_logic_binding_with_sensors("test/t161-two-owners", 1, 222, Some(&snapshot))
            .unwrap();
        let out_b = drain_actuator_outputs();
        assert!(
            out_b.is_empty(),
            "owner B outside threshold must not emit: {out_b:?}"
        );

        // No snapshot at all: inert MAX, so the less_than compare cannot fire
        // (and a stale small legacy distance cannot force a fire either).
        evaluate_logic_binding_with_sensors("test/t161-two-owners", 1, 111, None).unwrap();
        assert!(drain_actuator_outputs().is_empty());
    }

    #[test]
    fn producer_fires_sensor_event_only_on_rising_edge() {
        use crate::logic_evaluator::register_logic_graph;

        // Coin graph: collision(tag player) -> compare > 0 -> emit coin_collected.
        let asset = LogicGraphAsset {
            asset_id: "test/t161-coin".to_string(),
            logical_path: "test/t161-coin".to_string(),
            version: 1,
            builtin: false,
            nodes: vec![
                node(
                    "sensor_coin",
                    LogicNodeRole::Sensor,
                    "sensor.collision",
                    serde_json::json!({ "target_tag": "player" }),
                ),
                node(
                    "ctrl_compare",
                    LogicNodeRole::Controller,
                    "controller.compare",
                    serde_json::json!({ "operator": "greater_than", "threshold": 0.0 }),
                ),
                node(
                    "actuator_signal",
                    LogicNodeRole::Actuator,
                    "actuator.emit_signal",
                    serde_json::json!({ "signal_id": "coin_collected" }),
                ),
            ],
            edges: vec![
                LogicEdge {
                    from_node: NodeId::new("sensor_coin"),
                    from_port: PortId::new("collision"),
                    to_node: NodeId::new("ctrl_compare"),
                    to_port: PortId::new("a"),
                },
                LogicEdge {
                    from_node: NodeId::new("ctrl_compare"),
                    from_port: PortId::new("result"),
                    to_node: NodeId::new("actuator_signal"),
                    to_port: PortId::new("trigger"),
                },
            ],
            extension_data: std::collections::BTreeMap::new(),
        };
        register_logic_graph(asset);

        let sprite = |w: f32, h: f32| Sprite {
            custom_size: Some(Vec2::new(w, h)),
            ..Default::default()
        };

        crate::actuator_bus::test_helpers::install_fresh_session();

        #[derive(Debug, Hash, PartialEq, Eq, Clone)]
        struct ProducerChain;
        impl bevy::ecs::schedule::ScheduleLabel for ProducerChain {
            fn dyn_clone(&self) -> Box<(dyn bevy::ecs::schedule::ScheduleLabel + 'static)> {
                Box::new(self.clone())
            }
        }

        let mut app = App::new();
        app.init_resource::<SensorStateCache>();
        app.init_resource::<PositionalSensorSnapshot>();
        app.world_mut().insert_resource(Time::<()>::default());
        app.world_mut().insert_resource(Time::<Virtual>::default());
        // The graph registry is thread-local; keep every system on this
        // thread (same pattern as tests/play_keyboard_chain.rs).
        app.edit_schedule(ProducerChain, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.add_observer(crate::logic_dispatch::mark_bindings_dirty);
        app.add_systems(
            ProducerChain,
            (
                update_positional_sensors,
                crate::logic_dispatch::dispatch_dirty_bindings,
            )
                .chain(),
        );
        let frame = |app: &mut App| {
            app.world_mut().run_schedule(ProducerChain);
        };

        let coin = app
            .world_mut()
            .spawn((
                Name::new("Coin"),
                Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
                sprite(32.0, 32.0),
                LogicBinding {
                    asset_id: "test/t161-coin".to_string(),
                    version: 1,
                    dirty: false,
                    binding_version: 1,
                },
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((
                Name::new("Player"),
                Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
                sprite(48.0, 48.0),
            ))
            .id();
        let coin_bits = coin.to_bits();

        // Overlapping: exactly one edge (one version bump) across 3 frames.
        frame(&mut app);
        frame(&mut app);
        frame(&mut app);
        let snap = app.world().resource::<PositionalSensorSnapshot>();
        assert_eq!(snap.get(coin_bits, &NodeId::new("sensor_coin")), Some(1.0));
        let binding = app.world().get::<LogicBinding>(coin).unwrap();
        assert_eq!(
            binding.binding_version, 2,
            "edge must bump exactly once, no per-frame spam"
        );

        // Move away: snapshot drops to 0.0, still no new bump.
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation
            .x = 500.0;
        frame(&mut app);
        let snap = app.world().resource::<PositionalSensorSnapshot>();
        assert_eq!(snap.get(coin_bits, &NodeId::new("sensor_coin")), Some(0.0));
        assert_eq!(
            app.world()
                .get::<LogicBinding>(coin)
                .unwrap()
                .binding_version,
            2
        );

        // Move back: a fresh rising edge bumps once more.
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation
            .x = 10.0;
        frame(&mut app);
        assert_eq!(
            app.world()
                .get::<LogicBinding>(coin)
                .unwrap()
                .binding_version,
            3
        );
    }

    /// TASK-161 AC6 cost bound (spike §4.5): one producer pass over a
    /// synthetic 500-entity scene with 50 bindings (each evaluating
    /// collision + proximity against all candidates) must stay under
    /// 1 ms median. The measured median is printed for the record.
    #[test]
    fn producer_cost_500_entities_50_bindings_under_1ms() {
        let mut candidates: Vec<SensorCandidate> = (0..500u64)
            .map(|i| {
                let name = if i % 10 == 0 { "Player" } else { "Prop" };
                cand(
                    10_000 + i,
                    name,
                    box_at((i as f32) * 37.0 - 9000.0, (i as f32) * 13.0 - 3000.0, 32.0),
                )
            })
            .collect();
        // Owners are the first 50 candidates (bindings on those entities).
        let owners: Vec<(u64, Aabb)> = candidates[..50]
            .iter()
            .map(|c| (c.entity_bits, c.aabb))
            .collect();
        candidates.shrink_to_fit();

        // One producer pass as the system runs it: group by name once,
        // then each of the 50 bindings evaluates collision + proximity
        // over its matched set only.
        let run_pass = |candidates: &[SensorCandidate], owners: &[(u64, Aabb)]| {
            let groups = group_candidates(candidates);
            let matched = groups.get("player").map(|v| v.as_slice()).unwrap_or(&[]);
            let mut acc = 0.0f32;
            for (bits, aabb) in owners {
                acc += compute_sensor_value_among(true, *bits, aabb, matched).0;
                acc += compute_sensor_value_among(false, *bits, aabb, matched)
                    .0
                    .min(1000.0);
            }
            acc
        };

        // Warm-up, then median of 21 passes.
        let mut acc = run_pass(&candidates, &owners);
        let mut samples: Vec<std::time::Duration> = Vec::new();
        for _ in 0..21 {
            let start = std::time::Instant::now();
            acc += run_pass(&candidates, &owners);
            samples.push(start.elapsed());
        }
        samples.sort_unstable();
        let median = samples[samples.len() / 2];
        println!(
            "TASK161_COST median={median:?} min={:?} acc={acc}",
            samples[0]
        );
        assert!(acc.is_finite());
        assert!(
            median < std::time::Duration::from_millis(1),
            "producer pass median {median:?} exceeds the 1ms TASK-161 budget"
        );
    }
}
