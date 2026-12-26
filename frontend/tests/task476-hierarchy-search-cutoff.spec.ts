import { test, expect } from "@playwright/test";
import {
  ancestorIds,
  buildHierarchyIndex,
  searchVisibleEntities,
  visibleIdsForSearch,
  type HierarchyEntityRef,
  type HierarchyIndex,
} from "../src/components/hierarchy-index";

/**
 * TASK-476 — search stops at an already-included branch (Node-level).
 *
 * Characterization of the pre-change algorithm
 * (`visibleIdsForSearch`): for EVERY name match it walked the full
 * ancestor chain via `ancestorIds`, i.e. one `parentById.get` per
 * ancestor per match. On a 2000-deep chain with total match that is
 * 2001000 `parentById` reads (measured by the R9 probe, re-measured
 * in the task evidence); on a 2000-star, 3999.
 *
 * The change keeps an ancestor-closed `visible` set: the walk stops
 * at the first already-included ancestor (its branch is already in
 * the result) and rows already visible are skipped. No global cache:
 * the cutoff set is the per-call result set itself.
 *
 * This spec pins, with the pre-change algorithm as oracle:
 * - AC1: identical rows, identical row order and identical
 *   identifier insertion order across cycles, duplicates, missing
 *   parents and blank queries — the same 520-comparison corpus as
 *   the R9 probe (`sondas/busqueda.mjs`), reused as fixture.
 * - AC2: at most one `parentById` lookup per distinct id on
 *   2000-chain / 2000-star / inverted-chain with total match.
 *   Lookups are COUNTED per key, not inferred from wall time.
 *
 * Run (Node-only, no `page` fixture anywhere in this file):
 *   npx playwright test tests/task476-hierarchy-search-cutoff.spec.ts \
 *     --config=playwright.task476.config.ts
 */

/** Pre-change `visibleIdsForSearch` body, kept verbatim as oracle. */
function oracleVisibleIds(
  index: HierarchyIndex<HierarchyEntityRef>,
  query: string,
): Set<string> | null {
  const needle = query.trim().toLowerCase();
  if (needle === "") return null;
  const visible = new Set<string>();
  for (const entity of index.entityById.values()) {
    if (entity.name.toLowerCase().includes(needle)) {
      visible.add(entity.id);
      for (const ancestorId of ancestorIds(index, entity.id)) {
        visible.add(ancestorId);
      }
    }
  }
  return visible;
}

function oracleSearchVisibleEntities(
  entities: readonly HierarchyEntityRef[],
  index: HierarchyIndex<HierarchyEntityRef>,
  query: string,
): HierarchyEntityRef[] {
  const visible = oracleVisibleIds(index, query);
  if (visible === null) return [...entities];
  return entities.filter((entity) => visible.has(entity.id));
}

/** Map that counts `get` calls overall and per key. */
class CountingMap extends Map<string, string | null> {
  reads = 0;
  readonly perKey = new Map<string, number>();

  override get(key: string): string | null | undefined {
    this.reads += 1;
    this.perKey.set(key, (this.perKey.get(key) ?? 0) + 1);
    return super.get(key);
  }
}

function counted(
  index: HierarchyIndex<HierarchyEntityRef>,
): { index: HierarchyIndex<HierarchyEntityRef>; parentById: CountingMap } {
  const parentById = new CountingMap(index.parentById);
  return { index: { ...index, parentById }, parentById };
}

/**
 * R9 probe corpus (sondas/busqueda.mjs): hand fixtures for empty,
 * cycle + missing parent, duplicate ids and self-parent, plus 100
 * seeded pseudo-random scenes (50 rows, parents mod 55 so missing
 * ids, cycles and self-parents all occur).
 */
function corpus(): HierarchyEntityRef[][] {
  const fixtures: HierarchyEntityRef[][] = [
    [],
    [
      { id: "x", name: "Nube", parent: "y" },
      { id: "y", name: "sol", parent: "x" },
      { id: "z", name: "Nube", parent: "p" },
    ],
    [
      { id: "x", name: "sol" },
      { id: "x", name: "Nube" },
      { id: "z", name: "Nube", parent: "x" },
    ],
    [
      { id: "x", name: "sol", parent: "x" },
      { id: "z", name: "Nube", parent: "x" },
    ],
  ];
  let seed = 457;
  const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0);
  for (let f = 0; f < 100; f += 1) {
    fixtures.push(
      Array.from({ length: 50 }, (_, i) => ({
        id: String(i),
        name: random() % 5 ? "sol" : "Nube",
        parent: String(random() % 55),
      })),
    );
  }
  return fixtures;
}

const QUERIES = ["", "  ", "soL", " nubE ", "zzz"];

test.describe("TASK-476 search cutoff", { tag: ["@domain"] }, () => {
  test("AC1: identical rows, order and id-insertion order on the 520-case corpus", () => {
    let checks = 0;
    for (const rows of corpus()) {
      const index = buildHierarchyIndex(rows);
      for (const q of QUERIES) {
        // Fresh counting map per call: reads are asserted per invocation.
        const searchCounted = counted(index);
        expect(searchVisibleEntities(rows, searchCounted.index, q)).toEqual(
          oracleSearchVisibleEntities(rows, index, q),
        );

        const visibleCounted = counted(index);
        const actual = visibleIdsForSearch(visibleCounted.index, q);
        const expected = oracleVisibleIds(index, q);
        expect(actual === null ? null : [...actual]).toEqual(
          expected === null ? null : [...expected],
        );

        // AC2 on every corpus case too: <= 1 lookup per distinct id.
        for (const c of [searchCounted.parentById, visibleCounted.parentById]) {
          expect(c.reads).toBeLessThanOrEqual(index.entityById.size);
          for (const [id, n] of c.perKey) {
            expect(n, `parentById.get(${id})`).toBeLessThanOrEqual(1);
          }
        }
        checks += 1;
      }
    }
    expect(checks).toBe(520);
  });

  test("AC2: 2000 chain/star/inverted with total match: <=1 lookup per distinct id", () => {
    const N = 2000;
    for (const shape of ["estrella", "cadena", "cadena_invertida"] as const) {
      const rows: HierarchyEntityRef[] = Array.from({ length: N }, (_, i) => ({
        id: String(i),
        name: `Entity ${i}`,
        parent: i === 0 ? null : String(shape === "estrella" ? 0 : i - 1),
      }));
      if (shape === "cadena_invertida") rows.reverse();
      const index = buildHierarchyIndex(rows);

      const searchCounted = counted(index);
      const result = searchVisibleEntities(rows, searchCounted.index, "entity");
      expect(result).toHaveLength(N);
      expect(result).toEqual(oracleSearchVisibleEntities(rows, index, "entity"));

      const visibleCounted = counted(index);
      const visible = visibleIdsForSearch(visibleCounted.index, "entity");
      const expectedVisible = oracleVisibleIds(index, "entity");
      expect(visible === null ? null : [...visible]).toEqual(
        expectedVisible === null ? null : [...expectedVisible],
      );

      for (const [label, c] of [
        ["searchVisibleEntities", searchCounted.parentById],
        ["visibleIdsForSearch", visibleCounted.parentById],
      ] as const) {
        expect(c.reads, `${shape} ${label}: total parentById reads`).toBeLessThanOrEqual(N);
        for (const [id, n] of c.perKey) {
          expect(n, `${shape} ${label}: parentById.get(${id})`).toBeLessThanOrEqual(1);
        }
      }
      // eslint-disable-next-line no-console
      console.log(
        `TASK476_COUNT shape=${shape} n=${N} reads=${searchCounted.parentById.reads} readsVisible=${visibleCounted.parentById.reads}`,
      );
    }
  });

  test("blank query: every row, zero parentById lookups", () => {
    const rows: HierarchyEntityRef[] = [
      { id: "a", name: "Alpha", parent: "b" },
      { id: "b", name: "Beta", parent: null },
    ];
    const index = buildHierarchyIndex(rows);
    const { index: countedIndex, parentById } = counted(index);

    expect(visibleIdsForSearch(countedIndex, "  ")).toBeNull();
    expect(searchVisibleEntities(rows, countedIndex, "")).toEqual(rows);
    expect(parentById.reads).toBe(0);
  });
});
