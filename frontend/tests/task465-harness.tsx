/**
 * TASK-465 harness — mounts ONLY HierarchyPanel with a controlled
 * padre/hijo/sobrino scene (parent > child > grandchild) plus an
 * "other" root, mirroring the TASK-30 harness (no WASM app).
 *
 * TASK-465 additions over task30-harness:
 *  - Synthetic projected rows: an `instances` prop whose asset is
 *    served by bridge stubs registered on the engine-bridge
 *    registry (getEngineBridge() object) + `__bevyEngineStarted`,
 *    so the panel materializes TASK-79 read-only instance-child
 *    rows (inst_h1_root / inst_h1_child) that are displayed but
 *    absent from scene.entities.
 *  - deleteEntityCommand stub so the context menu (TASK-445 route)
 *    renders in the harness.
 *  - Fake parent replicates the Rust processor seam exactly like
 *    task30: every onReparent intent is logged as a "send";
 *    cycle-creating sends are rejected with the WouldCreateCycle
 *    cause and not applied; successful sends push an inverse so
 *    undo() restores the prior parent (entity order never changes,
 *    matching processor.rs apply).
 *
 * Exposes window.__task465:
 *  - reparentLog: every send (entityId, newParent)
 *  - errors: seam rejection causes ("Reparent failed: …")
 *  - undo(): revert the last successful send
 *  - snapshot(): [{id,parent}] in document order (null = root)
 */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import HierarchyPanel from "../src/components/HierarchyPanel";
import { getEngineBridge } from "../src/engine-bridge";
import type { SceneDocument } from "../src/hooks/useSceneState";
import type { EditorCommandDescriptor } from "../src/commands/editorCommands";

type Ent = SceneDocument["entities"][number];

const comp = [{ type_id: "editor.Transform2D", values: {} }];

function buildEntities(): Ent[] {
  const rows: Array<[string, string, string | null]> = [
    ["p465", "T465 Parent", null],
    ["c465", "T465 Child", "p465"],
    ["g465", "T465 Grandchild", "c465"],
    ["q465", "T465 Other", null],
  ];
  return rows.map(([id, name, parent]) => ({
    id,
    name,
    parent,
    components: comp,
  }));
}

// ── Synthetic instance asset served through bridge stubs ──────────
const ASSET_DOC = {
  asset_id: "asset-h1",
  logical_path: "assets/h1.sceneasset",
  role: "actor",
  version: 1,
  entities: [
    {
      local_id: "local-root",
      local_path: "/root",
      name: "Synthetic Root",
      components: [],
    },
    {
      local_id: "local-child",
      local_path: "/root/child",
      name: "Synthetic Child",
      components: [],
    },
  ],
  relationships: [],
  exposed_properties: [],
  metadata: {},
};

(window as unknown as { __bevyEngineStarted?: boolean }).__bevyEngineStarted =
  true;
const bridge = getEngineBridge() as Record<string, unknown>;
bridge.list_scene_assets = async () =>
  JSON.stringify([
    {
      asset_id: "asset-h1",
      logical_path: "assets/h1.sceneasset",
      role: "actor",
      current_version: 1,
    },
  ]);
bridge.open_scene_asset = async () => ASSET_DOC;
bridge.get_asset_document_json = async () => JSON.stringify(ASSET_DOC);
bridge.close_scene_asset = async () => undefined;

const INSTANCES = {
  inst_h1: {
    instance_id: "inst_h1",
    asset_ref: "assets/h1.sceneasset",
    asset_version_seen: 1,
    id_map: {
      "local-root": "inst_h1_root",
      "local-child": "inst_h1_child",
    },
    instance_components: [],
    component_overrides: [],
    orphaned_component_overrides: [],
  },
};

interface Task465Global {
  reparentLog: Array<[string, string | null]>;
  errors: string[];
  undo: () => void;
  snapshot: () => Array<{ id: string; parent: string | null }>;
}

const g: Task465Global = {
  reparentLog: [],
  errors: [],
  undo: () => undefined,
  snapshot: () => [],
};
(window as unknown as { __task465: Task465Global }).__task465 = g;

function wouldCreateCycle(
  entities: Ent[],
  entityId: string,
  newParent: string | null,
): boolean {
  const parentById = new Map(entities.map((e) => [e.id, e.parent ?? null]));
  let current: string | null = newParent;
  const seen = new Set<string>();
  while (current !== null && !seen.has(current)) {
    if (current === entityId) return true;
    seen.add(current);
    current = parentById.get(current) ?? null;
  }
  return false;
}

const deleteStub = {
  label: "Delete",
  run: () => undefined,
} as unknown as EditorCommandDescriptor;

function Harness(): React.JSX.Element {
  const [scene, setScene] = useState<SceneDocument>({
    version: "0.1",
    scene_id: "task465-harness",
    name: "TASK-465 harness",
    entities: buildEntities(),
  });
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  // Inverse stack for undo(): prior parent per successful send.
  const [undoStack, setUndoStack] = useState<
    Array<{ entityId: string; prevParent: string | null }>
  >([]);

  g.snapshot = () =>
    scene.entities.map((e) => ({ id: e.id, parent: e.parent ?? null }));

  g.undo = () => {
    const last = undoStack[undoStack.length - 1];
    if (!last) return;
    setUndoStack((prev) => prev.slice(0, -1));
    setScene((prev) => ({
      ...prev,
      entities: prev.entities.map((e) =>
        e.id === last.entityId
          ? { ...e, parent: last.prevParent ?? undefined }
          : e,
      ),
    }));
  };

  return (
    <HierarchyPanel
      scene={scene}
      selectedId={selectedId}
      selectedIds={selectedIds}
      instances={INSTANCES}
      deleteEntityCommand={deleteStub}
      onSelect={(id) => {
        setSelectedId(id);
        setSelectedIds(id ? new Set([id]) : new Set());
      }}
      onRename={() => undefined}
      onReparent={(entityId, newParent) => {
        g.reparentLog.push([entityId, newParent]);
        if (wouldCreateCycle(scene.entities, entityId, newParent)) {
          g.errors.push(`Reparent failed: WouldCreateCycle: ${entityId}`);
          return;
        }
        const prevParent =
          scene.entities.find((e) => e.id === entityId)?.parent ?? null;
        setUndoStack((prev) => [...prev, { entityId, prevParent }]);
        setScene((prev) => ({
          ...prev,
          entities: prev.entities.map((e) =>
            e.id === entityId ? { ...e, parent: newParent ?? undefined } : e,
          ),
        }));
      }}
    />
  );
}

createRoot(document.getElementById("root") as HTMLElement).render(<Harness />);
