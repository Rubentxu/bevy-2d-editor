/**
 * TASK-30 a11y harness — mounts ONLY HierarchyPanel with a small
 * preorder tree (no WASM app), mirroring the TASK-36 harness.
 *
 * Exposes window.__task30:
 *  - reparentLog: every (entityId, newParent) intent the panel emits
 *    through onReparent — the same prop drag-and-drop uses (TASK-16).
 *  - errors: seam rejections the fake parent surfaces the way
 *    useSceneHandlers.handleReparent surfaces SceneApi errors
 *    ("Reparent failed: …" toast; toast itself is proven in the
 *    full-app TASK-16 spec). A reparent that would create a cycle
 *    is rejected here and NOT applied, like the Rust processor.
 *  - renameLog / selectLog: rename and selection intents.
 *  - removeEntity(id): applies a parent-side delete (entity gone,
 *    selection cleared) the way handleDeleteEntity does, so the
 *    panel's focus-after-delete behavior is observable.
 */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import HierarchyPanel from "../src/components/HierarchyPanel";
import type { SceneDocument } from "../src/hooks/useSceneState";

type Ent = SceneDocument["entities"][number];

const comp = [{ type_id: "editor.Transform2D", values: {} }];

function buildEntities(): Ent[] {
  // Preorder: parent before its children.
  const rows: Array<[string, string, string | null]> = [
    ["root-a", "Alpha Root", null],
    ["a-child1", "Alpha Child", "root-a"],
    ["a-grand", "Needle Leaf", "a-child1"],
    ["a-child2", "Alpha Second", "root-a"],
    ["root-b", "Beta Root", null],
    ["b-child", "Beta Child", "root-b"],
    ["root-c", "Gamma Root", null],
  ];
  return rows.map(([id, name, parent]) => ({
    id,
    name,
    parent,
    components: comp,
  }));
}

interface Task30Global {
  reparentLog: Array<[string, string | null]>;
  errors: string[];
  renameLog: Array<[string, string]>;
  selectLog: Array<string | null>;
  removeEntity: (id: string) => void;
}

const g: Task30Global = {
  reparentLog: [],
  errors: [],
  renameLog: [],
  selectLog: [],
  removeEntity: () => undefined,
};
(window as unknown as { __task30: Task30Global }).__task30 = g;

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

function Harness(): React.JSX.Element {
  const [scene, setScene] = useState<SceneDocument>({
    version: "0.1",
    scene_id: "task30-harness",
    name: "TASK-30 harness",
    entities: buildEntities(),
  });
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());

  const onSelect = (id: string | null) => {
    g.selectLog.push(id);
    setSelectedId(id);
    setSelectedIds(id ? new Set([id]) : new Set());
  };

  g.removeEntity = (id: string) => {
    setScene((prev) => ({
      ...prev,
      entities: prev.entities.filter((e) => e.id !== id),
    }));
    // handleDeleteEntity clears the selection after dispatch.
    setSelectedId((prev) => (prev === id ? null : prev));
    setSelectedIds((prev) => {
      if (!prev.has(id)) return prev;
      const next = new Set(prev);
      next.delete(id);
      return next;
    });
  };

  return (
    <HierarchyPanel
      scene={scene}
      selectedId={selectedId}
      selectedIds={selectedIds}
      onSelect={onSelect}
      onRename={(entityId, newName) => {
        g.renameLog.push([entityId, newName]);
        setScene((prev) => ({
          ...prev,
          entities: prev.entities.map((e) =>
            e.id === entityId ? { ...e, name: newName } : e,
          ),
        }));
      }}
      onReparent={(entityId, newParent) => {
        g.reparentLog.push([entityId, newParent]);
        if (wouldCreateCycle(scene.entities, entityId, newParent)) {
          g.errors.push(`Reparent failed: WouldCreateCycle: ${entityId}`);
          return;
        }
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
