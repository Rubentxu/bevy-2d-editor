import { test, expect } from "@playwright/test";
import {
  ancestorIds,
  buildHierarchyIndex,
  searchVisibleEntities,
  visibleIdsForSearch,
  type HierarchyEntityRef,
} from "../src/components/hierarchy-index";

/**
 * TASK-29 — hierarchy index + ancestor-preserving search (Node-level).
 *
 * The repo has no Vitest; per TASK-17/18 idiom these browser-free
 * proofs run under Playwright's Node runner against the pure helper
 * extracted from HierarchyPanel (`src/components/hierarchy-index.ts`).
 * The complementary browser proof (search a grandchild, see its
 * ancestors indented, select it) is `task29-hierarchy-search.spec.ts`.
 *
 * Legacy semantics characterized from the pre-TASK-29 panel:
 * - order = `scene.entities` array order (never a tree DFS);
 * - depth = number of existing ancestors (missing parent stops the
 *   walk; child of a missing parent is depth 0);
 * - search matched `name` only and dropped ancestors entirely.
 *
 * Falsation: the cyclic/self-parent fixtures below loop forever
 * under an unguarded parent walk (the naive recursion this helper
 * replaces in spirit) — the spec passing at all proves termination;
 * a regression that removes the visited guard hangs the worker and
 * fails on the suite timeout instead of passing.
 *
 * Run (Node-only, no `page` fixture anywhere in this file):
 *   npx playwright test tests/task29-hierarchy-index.spec.ts \
 *     --config=playwright.domain.config.ts
 *
 * Binding gate (the default `npx tsc --noEmit` only covers `src`):
 *   npx tsc --noEmit --strict --target ES2022 --module ESNext \
 *     --moduleResolution bundler --esModuleInterop --skipLibCheck \
 *     --forceConsistentCasingInFileNames \
 *     src/components/hierarchy-index.ts \
 *     tests/task29-hierarchy-index.spec.ts
 */

function ent(id: string, parent: string | null, name = id): HierarchyEntityRef {
  return { id, name, parent };
}

/** root -> mid -> leaf, plus a sibling branch and an unrelated root. */
function sampleTree(): HierarchyEntityRef[] {
  return [
    ent("root", null, "Alpha Root"),
    ent("mid", "root", "Alpha Mid"),
    ent("leaf", "mid", "Needle Leaf"),
    ent("sibling", "root", "Alpha Sibling"),
    ent("other", null, "Other Root"),
  ];
}

test.describe("TASK-29 hierarchy index", { tag: ["@domain"] }, () => {
  test("10k chain: depths, ancestors and linear-time build", () => {
    const N = 10_000;
    const entities: HierarchyEntityRef[] = [];
    for (let i = 0; i < N; i += 1) {
      entities.push(ent(`e${i}`, i === 0 ? null : `e${i - 1}`));
    }

    const started = performance.now();
    const index = buildHierarchyIndex(entities);
    const elapsedMs = performance.now() - started;

    expect(index.entityById.size).toBe(N);
    expect(index.depthById.get("e0")).toBe(0);
    expect(index.depthById.get("e1")).toBe(1);
    expect(index.depthById.get(`e${N - 1}`)).toBe(N - 1);
    expect(index.childrenByParent.get("e0")).toHaveLength(1);
    expect(index.childrenByParent.get(null)).toHaveLength(1);
    expect(index.warnings).toEqual([]);

    const ancestors = ancestorIds(index, `e${N - 1}`);
    expect(ancestors).toHaveLength(N - 1);
    expect(ancestors[0]).toBe("e0");
    expect(ancestors[N - 2]).toBe(`e${N - 2}`);

    // Complexity assertion: the legacy per-row walk is O(depth x n)
    // per row and cannot build a 10k chain anywhere near this bound.
    expect(elapsedMs).toBeLessThan(5_000);
  });

  test("10k wide tree: every entity is a root at depth 0", () => {
    const entities = Array.from({ length: 10_000 }, (_, i) =>
      ent(`r${i}`, null),
    );
    const index = buildHierarchyIndex(entities);
    expect(index.depthById.size).toBe(10_000);
    expect(index.childrenByParent.get(null)).toHaveLength(10_000);
    for (const depth of index.depthById.values()) expect(depth).toBe(0);
    expect(index.warnings).toEqual([]);
  });

  test("balanced tree depths match the legacy parent walk", () => {
    const index = buildHierarchyIndex(sampleTree());
    expect(index.depthById.get("root")).toBe(0);
    expect(index.depthById.get("mid")).toBe(1);
    expect(index.depthById.get("leaf")).toBe(2);
    expect(index.depthById.get("sibling")).toBe(1);
    expect(index.depthById.get("other")).toBe(0);
    expect(index.parentById.get("leaf")).toBe("mid");
    expect(index.parentById.get("root")).toBeNull();
    expect(index.childrenByParent.get("root")).toHaveLength(2);
    expect(ancestorIds(index, "leaf")).toEqual(["root", "mid"]);
    expect(ancestorIds(index, "root")).toEqual([]);
    expect(ancestorIds(index, "ghost")).toEqual([]);
  });

  test("search keeps ancestors of matches, order and indentation inputs", () => {
    const entities = sampleTree();
    const index = buildHierarchyIndex(entities);

    const visible = searchVisibleEntities(entities, index, "needle");
    // Ancestors root+mid stay visible; sibling/other branches hide.
    expect(visible.map((e) => e.id)).toEqual(["root", "mid", "leaf"]);
    // Indentation preserved: depths are the full-tree depths.
    expect(visible.map((e) => index.depthById.get(e.id))).toEqual([0, 1, 2]);

    expect(visibleIdsForSearch(index, "  NEEDLE ")).toEqual(
      new Set(["root", "mid", "leaf"]),
    );
    expect(visibleIdsForSearch(index, "")).toBeNull();
    expect(visibleIdsForSearch(index, "   ")).toBeNull();
    expect(searchVisibleEntities(entities, index, "")).toHaveLength(5);
    expect(searchVisibleEntities(entities, index, "zzz-no-match")).toEqual([]);
  });

  test("search matching a root does not drag in its descendants", () => {
    const entities = sampleTree();
    const index = buildHierarchyIndex(entities);
    // "Other Root" matches only itself; "Alpha Root" matches root only —
    // descendants appear only when they match or are ancestors.
    expect(
      searchVisibleEntities(entities, index, "other").map((e) => e.id),
    ).toEqual(["other"]);
    expect(
      searchVisibleEntities(entities, index, "alpha root").map((e) => e.id),
    ).toEqual(["root"]);
  });

  test("parent cycle terminates, warns, and still indexes every entity", () => {
    const entities = [
      ent("a", "c"),
      ent("b", "a"),
      ent("c", "b"),
      ent("d", "a"),
      ent("root", null),
    ];
    const index = buildHierarchyIndex(entities);

    expect(index.depthById.size).toBe(5);
    for (const depth of index.depthById.values()) {
      expect(Number.isFinite(depth)).toBe(true);
    }
    expect(index.cyclicIds).toEqual(new Set(["a", "b", "c"]));
    const cycleWarnings = index.warnings.filter((w) => w.kind === "cycle");
    expect(cycleWarnings).toHaveLength(1);
    if (cycleWarnings[0].kind === "cycle") {
      expect(new Set(cycleWarnings[0].entityIds)).toEqual(
        new Set(["a", "b", "c"]),
      );
    }
    // Ancestor walk over a cycle is bounded and excludes the entity.
    const ancestors = ancestorIds(index, "d");
    expect(ancestors.length).toBeLessThanOrEqual(3);
    expect(ancestors).not.toContain("d");
    // Search over a cyclic tree still terminates and keeps context.
    const visible = searchVisibleEntities(entities, index, "d");
    expect(visible.map((e) => e.id)).toContain("d");
  });

  test("self-parent terminates as a one-node cycle at depth 0", () => {
    const index = buildHierarchyIndex([ent("self", "self")]);
    expect(index.depthById.get("self")).toBe(0);
    expect(index.cyclicIds).toEqual(new Set(["self"]));
    expect(index.warnings).toEqual([{ kind: "cycle", entityIds: ["self"] }]);
    expect(ancestorIds(index, "self")).toEqual([]);
    expect(index.parentById.get("self")).toBeNull();
  });

  test("missing parent: depth counts existing ancestors only (legacy)", () => {
    const entities = [
      ent("orphan", "ghost"),
      ent("child", "orphan"),
      ent("grandchild", "child"),
      ent("root", null),
    ];
    const index = buildHierarchyIndex(entities);

    expect(index.depthById.get("orphan")).toBe(0);
    expect(index.depthById.get("child")).toBe(1);
    expect(index.depthById.get("grandchild")).toBe(2);
    expect(index.orphanedIds).toEqual(new Set(["orphan"]));
    expect(index.warnings).toEqual([
      { kind: "missing-parent", entityId: "orphan", parentId: "ghost" },
    ]);
    expect(index.parentById.get("orphan")).toBeNull();
    expect(ancestorIds(index, "grandchild")).toEqual(["orphan", "child"]);
    // Orphans render in the root bucket instead of disappearing.
    expect((index.childrenByParent.get(null) ?? []).map((e) => e.id)).toEqual(
      expect.arrayContaining(["orphan", "root"]),
    );
    // Search for the grandchild keeps the orphan ancestor visible.
    expect(
      searchVisibleEntities(entities, index, "grandchild").map((e) => e.id),
    ).toEqual(["orphan", "child", "grandchild"]);
  });

  test("duplicate ids resolve first-wins without crashing", () => {
    const entities = [
      ent("dup", null, "First"),
      ent("dup", "root", "Second"),
      ent("root", null),
    ];
    const index = buildHierarchyIndex(entities);
    expect(index.entityById.size).toBe(2);
    expect(index.entityById.get("dup")?.name).toBe("First");
    expect(index.depthById.get("dup")).toBe(0);
  });

  test("empty scene indexes to empty maps and no warnings", () => {
    const index = buildHierarchyIndex([]);
    expect(index.entityById.size).toBe(0);
    expect(index.depthById.size).toBe(0);
    expect(index.warnings).toEqual([]);
    expect(searchVisibleEntities([], index, "x")).toEqual([]);
  });
});
