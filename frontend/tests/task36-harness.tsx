/**
 * TASK-36 measurement harness — mounts ONLY HierarchyPanel with a
 * synthetic scene (no WASM app), so the spec measures the panel's
 * real React render/scroll/select cost at 10k entities.
 *
 * URL params:
 *   ?n=10000          entity count (default 10000)
 *   ?shape=tree|flat|chain  tree: 100 roots x (root + 9 children + 90
 *                     grandchildren) = 10000, depth <= 2.
 *                     flat: every entity a root.
 *                     chain (TASK-476): e{i} parent e{i-1}, depth n-1;
 *                     last entity named "Needle Deep Entity".
 *
 * Exposes window.__task36 = { mountMs, selectLog, reparentLog }.
 * mountMs: performance.now() delta from just-before createRoot
 * render to the second rAF after it (i.e. mounted + first paint).
 */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import HierarchyPanel from "../src/components/HierarchyPanel";
import type { SceneDocument } from "../src/hooks/useSceneState";

type Ent = SceneDocument["entities"][number];

function buildEntities(n: number, shape: string): Ent[] {
  const entities: Ent[] = [];
  const comp = [{ type_id: "editor.Transform2D", values: {} }];
  if (shape === "chain") {
    for (let i = 0; i < n; i += 1) {
      entities.push({
        id: `e${i}`,
        name: i === n - 1 ? "Needle Deep Entity" : `Entity ${i}`,
        parent: i === 0 ? null : `e${i - 1}`,
        components: comp,
      });
    }
    return entities;
  }
  if (shape === "flat") {
    for (let i = 0; i < n; i += 1) {
      entities.push({
        id: `e${i}`,
        name: `Entity ${i}`,
        parent: null,
        components: comp,
      });
    }
    return entities;
  }
  // tree: groups of 100 (1 root + 9 children + 90 grandchildren)
  let i = 0;
  while (i < n) {
    const rootId = `e${i}`;
    entities.push({
      id: rootId,
      name: `Root ${i}`,
      parent: null,
      components: comp,
    });
    i += 1;
    for (let c = 0; c < 9 && i < n; c += 1) {
      entities.push({
        id: `e${i}`,
        name: `Child ${i}`,
        parent: rootId,
        components: comp,
      });
      i += 1;
    }
    for (let g = 0; g < 90 && i < n; g += 1) {
      entities.push({
        id: `e${i}`,
        name: i === n - 1 ? "Needle Deep Entity" : `Leaf ${i}`,
        parent: rootId,
        components: comp,
      });
      i += 1;
    }
  }
  return entities;
}

const params = new URLSearchParams(location.search);
const n = Number(params.get("n") ?? "10000");
const shape = params.get("shape") ?? "tree";

const initialScene: SceneDocument = {
  version: "0.1",
  scene_id: "task36-harness",
  name: "TASK-36 harness",
  entities: buildEntities(n, shape),
};

interface Task36Global {
  mountMs: number | null;
  selectLog: Array<string | null>;
  reparentLog: Array<[string, string | null]>;
  entityCount: number;
}
const g: Task36Global = {
  mountMs: null,
  selectLog: [],
  reparentLog: [],
  entityCount: n,
};
(window as unknown as { __task36: Task36Global }).__task36 = g;

function Harness(): React.JSX.Element {
  const [scene, setScene] = useState(initialScene);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());

  const onSelect = (id: string | null) => {
    g.selectLog.push(id);
    setSelectedId(id);
    setSelectedIds(id ? new Set([id]) : new Set());
  };

  return (
    <HierarchyPanel
      scene={scene}
      selectedId={selectedId}
      selectedIds={selectedIds}
      onSelect={onSelect}
      onRename={(entityId, newName) =>
        setScene({
          ...scene,
          entities: scene.entities.map((e) =>
            e.id === entityId ? { ...e, name: newName } : e,
          ),
        })
      }
      onReparent={(entityId, newParent) => {
        g.reparentLog.push([entityId, newParent]);
        setScene({
          ...scene,
          entities: scene.entities.map((e) =>
            e.id === entityId ? { ...e, parent: newParent ?? undefined } : e,
          ),
        });
      }}
      onSelectModifier={(id, modifier) => {
        g.selectLog.push(`${modifier}:${id}`);
        if (modifier === "toggle") {
          const next = new Set(selectedIds);
          if (next.has(id)) next.delete(id);
          else next.add(id);
          setSelectedIds(next);
          setSelectedId(id);
        }
      }}
    />
  );
}

const t0 = performance.now();
createRoot(document.getElementById("root") as HTMLElement).render(<Harness />);
requestAnimationFrame(() =>
  requestAnimationFrame(() => {
    g.mountMs = performance.now() - t0;
  }),
);
