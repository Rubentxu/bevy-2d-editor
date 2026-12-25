/**
 * TASK-32 evidence harness — mounts the real HierarchyPanel,
 * InspectorPanel and ComponentCard against the real src/styles.css
 * (tokens + themes), without the WASM editor.
 *
 * The editor bridge is the window object (EditorGateway.readBridge
 * returns window live), so the harness stubs the four bindings the
 * inspector's mount effects call:
 *  - __bevyEngineStarted = true so waitForEditorReady resolves
 *  - list_scene_assets -> "[]" (fetchAssetForInstance finds no entry
 *    and the resolved-entity pipeline settles to the entity's own
 *    components, exactly as its null branch in InspectorPanel does)
 *  - get_resync_reports -> one report for inst_t32 with stale+conflict
 *    so the resync warning banner renders from real panel logic
 *  - get_logic_graph / get_logic_log_state -> benign JSON so
 *    useLogicGraph's mount refresh settles without console errors
 *
 * Fixture coverage (one row per hierarchy badge variant):
 *  - inst_t32_root: instance child, selected in the inspector
 *  - inst_b1_root / inst_b2_root / inst_b3_root / inst_b4_root:
 *    override badges active / stale / conflict / orphaned
 *  - logic-1 (editor.LogicBinding): logic badge
 *  - broken-1 (type endsWith Broken): warning badge
 *  - orphan-1 (parent missing): hierarchy tree-warning banner
 *
 * The standalone ComponentCard (right column) mounts the real
 * component with per-field override statuses so its indicators,
 * remove button and field inputs are observable without WASM —
 * inside InspectorPanel those indicators depend on the asset
 * pipeline (fetchAssetForInstance), which this harness deliberately
 * leaves empty.
 */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import "../src/styles.css";
import HierarchyPanel from "../src/components/HierarchyPanel";
import InspectorPanel from "../src/components/InspectorPanel";
import ComponentCard from "../src/components/ComponentCard";
import type { SceneDocument } from "../src/hooks/useSceneState";
import type {
  ComponentOverride,
  SceneInstance,
} from "../src/services/scene-assets";
import { getEngineBridge } from "../src/engine-bridge";

// TASK-329: the gateway bridge is the engine-bridge registry object
// (no engine init runs in this harness), so stub bindings there. The
// window readiness flag stays for editor-ready/wait.ts pollers.
const w = window as unknown as Record<string, unknown>;
w.__bevyEngineStarted = true;
const bridge = getEngineBridge() as Record<string, unknown>;
bridge.__bevyEngineStarted = true;
bridge.list_scene_assets = async () => "[]";
bridge.get_resync_reports = async () =>
  JSON.stringify([
    [
      "inst_t32",
      { active: 1, orphaned: 1, stale: 1, conflict: 1, rebound: 0 },
    ],
  ]);
bridge.get_logic_graph = async () => "null";
bridge.get_logic_log_state = async () =>
  JSON.stringify({ size: 0, can_undo: false, can_redo: false, cursor: 0 });
bridge.get_node_descriptors = async () => "[]";

function patch(
  fieldPath: string[],
  status: ComponentOverride["status"],
  value: unknown,
): ComponentOverride {
  return {
    target_local_id: "root",
    component_type_id: "editor.Transform2D",
    field_path: fieldPath,
    value,
    status,
  };
}

function instance(
  instanceId: string,
  overrides: ComponentOverride[],
  orphaned: ComponentOverride[] = [],
): SceneInstance {
  return {
    instance_id: instanceId,
    asset_ref: "assets/task32.actor",
    asset_version_seen: 1,
    id_map: { root: `${instanceId}_root` },
    instance_components: [],
    component_overrides: overrides,
    orphaned_component_overrides: orphaned,
  };
}

const instances: Record<string, SceneInstance> = {
  inst_t32: instance("inst_t32", [
    patch(["translation", "x"], "active", 5),
    patch(["rotation"], "stale", 1),
    patch(["translation", "y"], "conflict", 9),
  ], [patch(["scale"], "orphaned", 2)]),
  inst_b1: instance("inst_b1", [patch(["translation", "x"], "active", 1)]),
  inst_b2: instance("inst_b2", [patch(["rotation"], "stale", 1)]),
  inst_b3: instance("inst_b3", [patch(["translation", "y"], "conflict", 1)]),
  inst_b4: instance(
    "inst_b4",
    [],
    [patch(["scale"], "orphaned", 1)],
  ),
};

const transform = {
  type_id: "editor.Transform2D",
  values: { translation: { x: 1, y: 2 }, rotation: 0, scale: 1 },
};

function buildScene(): SceneDocument {
  return {
    version: "0.1",
    scene_id: "task32-harness",
    name: "TASK-32 harness",
    entities: [
      { id: "inst_t32_root", name: "Instance Root", parent: null, components: [transform] },
      { id: "inst_b1_root", name: "Badge Active", parent: null, components: [transform] },
      { id: "inst_b2_root", name: "Badge Stale", parent: null, components: [transform] },
      { id: "inst_b3_root", name: "Badge Conflict", parent: null, components: [transform] },
      { id: "inst_b4_root", name: "Badge Orphaned", parent: null, components: [transform] },
      {
        id: "logic-1",
        name: "Logic Bound",
        parent: null,
        components: [{ type_id: "editor.LogicBinding", values: {} }],
      },
      {
        id: "broken-1",
        name: "Broken One",
        parent: null,
        components: [{ type_id: "editor.Broken", values: {} }],
      },
      {
        id: "orphan-1",
        // TASK-366: duplicated label so broken-1 renders the
        // attenuated .id disambiguator this harness probes below.
        name: "Broken One",
        parent: "missing-parent",
        components: [transform],
      },
      // TASK-366: duplicated label for the same reason (inst_t32_root).
      { id: "plain-1", name: "Instance Root", parent: null, components: [transform] },
    ],
  };
}

function Harness(): React.JSX.Element {
  const [scene] = useState<SceneDocument>(buildScene);
  const [selectedId, setSelectedId] = useState<string | null>(
    "inst_t32_root",
  );
  const noop = () => undefined;

  return (
    <>
      <div className="harness-col">
        <HierarchyPanel
          scene={scene}
          selectedId={selectedId}
          selectedIds={selectedId ? new Set([selectedId]) : new Set()}
          onSelect={setSelectedId}
          onRename={noop}
          onReparent={noop}
          instances={instances}
          onCreateEntity={noop}
        />
      </div>
      <div className="harness-col">
        <InspectorPanel
          scene={scene}
          selectedId={selectedId}
          selectedIds={selectedId ? new Set([selectedId]) : new Set()}
          onRename={noop}
          onSetField={noop}
          onRemoveComponent={noop}
          onAddComponent={noop}
          instances={instances}
        />
      </div>
      <div className="harness-card-col" data-testid="task32-card-col">
        <ComponentCard
          component={{
            type_id: "editor.Sprite2D",
            values: {
              asset: "player.png",
              label: "Hero",
              opacity: 0.5,
              tint: "#ffffff",
            },
          }}
          entityId="inst_t32_root"
          onCommit={noop}
          onRemove={noop}
          fieldOverrideStatus={{
            asset: "conflict",
            label: "stale",
            opacity: "active",
            tint: "orphaned",
          }}
          fieldOverrideDetail={{
            asset: {
              origin: "assets/task32.actor",
              effectiveValue: '"player.png"',
              sourceValue: '"player.png"',
            },
          }}
          onRevertField={noop}
          onJumpToSource={noop}
        />
      </div>
    </>
  );
}

createRoot(document.getElementById("root") as HTMLElement).render(<Harness />);
