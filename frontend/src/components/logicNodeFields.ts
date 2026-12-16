/**
 * Editable `field_values` specs per logic node type (TASK-67).
 *
 * Source of truth: the `field_values` reads in the Rust evaluators
 * (`crates/editor-bevy/src/logic_evaluator.rs` — both the evaluator
 * `evaluate` impls and `submit_actuator_outputs_from_node`). The Rust
 * `NodeDescriptor` travels to the frontend (ports/role/category) but
 * declares no parameters — `ParamSpec` exists in `editor-model` yet is
 * not wired into `NodeDescriptor` seeding — so the field list each
 * evaluator actually consumes is declared here, next to the editor
 * surface that writes it via `SetNodeField`. Only keys the code reads
 * are listed (defaults mirror the `unwrap_or` fallbacks); keep this
 * map in sync when an evaluator starts reading a new key.
 *
 * Node types absent from the map read no `field_values` and therefore
 * expose no editable fields (`controller.if`, `controller.and`,
 * `sensor.always`).
 * `sensor.collision`/`sensor.proximity` read `target_tag` in the Bevy
 * positional producer (`positional_sensors.rs`, TASK-161): it matches
 * the effective entity name (ASCII case-insensitive, trimmed; empty is
 * inert fail-closed, so the field is not `required`). The proximity
 * node's legacy `distance` field is obsolete — the threshold lives in
 * the downstream `controller.compare` — and is no longer declared.
 * `actuator.modify_health` likewise does not read `clamp_min` today.
 */

export type NodeFieldKind = "text" | "number" | "select" | "boolean";

export interface NodeFieldSpec {
  /** Key stored in `LogicNode.field_values`. */
  name: string;
  /** Human-readable label shown in the inspector. */
  label: string;
  kind: NodeFieldKind;
  /** Text fields that must be non-empty to save (empty is a diagnosed no-op in Rust). */
  required?: boolean;
  /** Allowed values for `kind: "select"`. */
  options?: string[];
  /** Value shown when `field_values` has no entry (mirrors the Rust fallback). */
  defaultValue?: string | number | boolean;
}

export const NODE_FIELD_SPECS: Record<string, NodeFieldSpec[]> = {
  "sensor.key_pressed": [
    { name: "key", label: "Key", kind: "text", defaultValue: "Space" },
  ],
  "controller.gate": [
    { name: "enabled", label: "Enabled", kind: "boolean", defaultValue: true },
  ],
  "actuator.apply_impulse": [
    {
      name: "direction",
      label: "Direction",
      kind: "select",
      options: ["up", "down", "left", "right"],
      defaultValue: "up",
    },
    { name: "force", label: "Force", kind: "number", defaultValue: 1 },
  ],
  "controller.compare": [
    {
      name: "operator",
      label: "Operator",
      kind: "select",
      options: ["greater_than", "less_than", "equals"],
      defaultValue: "greater_than",
    },
    { name: "threshold", label: "Threshold", kind: "number", defaultValue: 0 },
  ],
  "actuator.modify_health": [
    { name: "delta", label: "Delta", kind: "number", defaultValue: 0 },
  ],
  "sensor.collision": [
    { name: "target_tag", label: "Target Tag", kind: "text", defaultValue: "" },
  ],
  "sensor.proximity": [
    { name: "target_tag", label: "Target Tag", kind: "text", defaultValue: "" },
  ],
  "actuator.emit_signal": [
    {
      name: "signal_id",
      label: "Signal ID",
      kind: "text",
      required: true,
      defaultValue: "unknown",
    },
  ],
  "sensor.animation_marker": [
    { name: "marker", label: "Marker", kind: "text", required: true },
  ],
  "actuator.set_animation": [
    { name: "clip", label: "Clip", kind: "text", required: true },
  ],
  // TASK-163: absolute destination derived at submit time from these
  // scalars (no Vec2 port, no Vec2 field kind — spike TASK-159).
  "actuator.translate": [
    { name: "x", label: "Position X", kind: "number", defaultValue: 0 },
    { name: "y", label: "Position Y", kind: "number", defaultValue: 0 },
  ],
};

/** Editable fields declared for a node type (empty when the type reads none). */
export function getNodeFieldSpecs(nodeTypeId: string): NodeFieldSpec[] {
  return NODE_FIELD_SPECS[nodeTypeId] ?? [];
}
