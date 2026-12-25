import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * Mid-apply fault restoration (H0.03 / TASK-3)
 *
 * Formal characterization of `approve_selected_ops` when an op fails at
 * position k of n (fault injection: SetComponentField against a
 * non-existent entity → CommandError::EntityNotFound through the REAL
 * kernel dispatch):
 *
 *  - AC#1: the pending ChangeSet retains every not-yet-applied op
 *    (including the failed one) — nothing is lost.
 *  - AC#2: already-executed ops stay applied and are unambiguously
 *    observable in the scene (the WASM approval path is apply-and-record,
 *    not rollback — kernel `partial_apply` is the atomic variant; this
 *    contract distinction feeds TASK-4's cross-resource atomicity).
 *  - AC#3: normalization happens BEFORE any mutation (TASK-2); this spec
 *    exercises the before/after ChangeSet comparison and the retry UAT.
 *
 * Read surfaces: `get_pending_change_sets` returns summaries (`op_count`,
 * no `ops` payload — see PendingChangeSetSummary). The full payload is
 * read through `get_pending_change_set_ops` when the engine bridge
 * forwards it; until then, the identity of the retained head op is
 * proven behaviorally (approving index 0 fails again on the ghost
 * entity and mutates nothing).
 */

const SCENE = {
  version: "1",
  scene_id: "mid-apply-e2e",
  name: "Mid Apply E2E",
  entities: [
    {
      id: "e1",
      name: "OriginalName",
      components: [
        { type_id: "editor.Name", values: { name: "OriginalName" } },
      ],
    },
  ],
};

const OP_CREATE = {
  type: "CreateEntity",
  id: "e3",
  name: "CreatedEntity",
  components: [{ type_id: "editor.Name", values: { name: "CreatedEntity" } }],
};

const OP_FAILING = {
  type: "SetComponentField",
  entity_id: "ghost",
  type_id: "editor.Name",
  field_path: "name",
  value: { name: "never" },
};

const OP_RENAME = {
  type: "RenameEntity",
  entity_id: "e1",
  new_name: "RenamedE1",
};

/** Summary (op_count) of a pending ChangeSet, or undefined when absent. */
async function pendingSummaryById(
  page: import("@playwright/test").Page,
  changeId: string,
) {
  const raw = await page.evaluate(() =>
    (window as any).__editorTest__.get_pending_change_sets(),
  );
  const pending =
    typeof raw === "string" ? (raw ? JSON.parse(raw) : []) : (raw ?? []);
  return (pending as Array<Record<string, unknown>>).find(
    (cs) => cs["id"] === changeId,
  );
}

/**
 * Full ops payload of a pending ChangeSet.
 * Returns the ops array, `undefined` when the ChangeSet is gone, or
 * `null` when the bridge does not forward `get_pending_change_set_ops`
 * yet (callers then fall back to behavioral identity proofs).
 */
async function pendingOpsById(
  page: import("@playwright/test").Page,
  changeId: string,
): Promise<Array<Record<string, unknown>> | undefined | null> {
  return page.evaluate((cid: string) => {
    const fn = (window as any).__editorTest__.get_pending_change_set_ops;
    if (typeof fn !== "function") return null;
    try {
      const raw = fn(cid);
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    } catch {
      return undefined;
    }
  }, changeId);
}

/**
 * Behavioral proof that the retained head op is the failing ghost op:
 * approving index 0 fails on "ghost" and leaves the pending set intact.
 */
async function expectHeadIsFailingOp(
  page: import("@playwright/test").Page,
  changeId: string,
) {
  const probe = await page.evaluate(
    ([id]) => {
      try {
        (window as any).__editorTest__.approve_selected_ops(id, JSON.stringify([0]));
        return { ok: true, error: "" };
      } catch (e) {
        return { ok: false, error: String(e) };
      }
    },
    [changeId],
  );
  expect(probe.ok).toBe(false);
  expect(probe.error).toContain("ghost");
}

test.describe("mid-apply fault restoration", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      SCENE,
    );
  });

  test("fault at op 2 of 3: applied op persists, tail + failed op restored", async ({
    page,
  }) => {
    const changeId = `mid-apply-${Date.now()}`;
    const submitted = await page.evaluate(
      ([id, ops]) =>
        (window as any).__editorTest__.submit_pending_change_set(
          JSON.stringify({
            id,
            origin: "Human",
            actor: "user",
            rationale: "H0.03 fault injection (op 2 of 3 fails)",
            ops,
            submitted_at_ms: Date.now(),
          }),
        ),
      [changeId, [OP_CREATE, OP_FAILING, OP_RENAME]],
    );
    expect(submitted).toBeTruthy();

    // Before: the full 3-op corpus is pending.
    const before = await pendingSummaryById(page, changeId);
    expect(before).toBeTruthy();
    expect(before!["op_count"]).toBe(3);
    const beforeOps = await pendingOpsById(page, changeId);
    if (beforeOps !== null) {
      expect(beforeOps?.length).toBe(3);
    }

    // Fault injection: approve all three; op 2 (the ghost SetComponentField)
    // fails through the real kernel dispatch.
    const approval = await page.evaluate(
      ([id]) => {
        try {
          return {
            ok: true,
            value: (window as any).__editorTest__.approve_selected_ops(
              id,
              JSON.stringify([0, 1, 2]),
            ),
          };
        } catch (e) {
          return { ok: false, error: String(e) };
        }
      },
      [changeId],
    );
    expect(approval.ok).toBe(false);
    expect(String((approval as { error: string }).error)).toContain("ghost");

    // AC#1: after the failure the pending ChangeSet keeps every
    // not-yet-applied op — the failed one AND the tail — in original order.
    const after = await pendingSummaryById(page, changeId);
    expect(after).toBeTruthy();
    expect(after!["op_count"]).toBe(2);
    const restoredOps = await pendingOpsById(page, changeId);
    if (restoredOps !== null) {
      expect(restoredOps?.length).toBe(2);
      expect(restoredOps![0]).toMatchObject(OP_FAILING);
      expect(restoredOps![1]).toMatchObject(OP_RENAME);
    } else {
      // No ops surface yet: prove the head is still the ghost op and the
      // probe itself mutates nothing (op_count unchanged afterwards).
      await expectHeadIsFailingOp(page, changeId);
      const afterProbe = await pendingSummaryById(page, changeId);
      expect(afterProbe!["op_count"]).toBe(2);
    }

    // AC#2: the executed op stays applied and unambiguously observable —
    // e3 exists in the scene while e1's rename (not yet applied) has not
    // happened.
    const snap = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_scene_snapshot()),
    );
    const names = snap.entities.map((e: { name: string }) => e.name).sort();
    expect(names).toEqual(["CreatedEntity", "OriginalName"]);
  });

  test("retry after mid-apply failure applies the tail; failed op stays until rejected", async ({
    page,
  }) => {
    const changeId = `mid-apply-retry-${Date.now()}`;
    await page.evaluate(
      ([id, ops]) =>
        (window as any).__editorTest__.submit_pending_change_set(
          JSON.stringify({
            id,
            origin: "Human",
            actor: "user",
            rationale: "H0.03 retry UAT after mid-apply failure",
            ops,
            submitted_at_ms: Date.now(),
          }),
        ),
      [changeId, [OP_CREATE, OP_FAILING, OP_RENAME]],
    );

    // First approval fails at op 2.
    const first = await page.evaluate(
      ([id]) => {
        try {
          (window as any).__editorTest__.approve_selected_ops(id, JSON.stringify([0, 1, 2]));
          return { ok: true };
        } catch (e) {
          return { ok: false, error: String(e) };
        }
      },
      [changeId],
    );
    expect(first.ok).toBe(false);

    // Retry UAT: approve the remaining tail (restored index 1 = OP_RENAME).
    const retry = await page.evaluate(
      ([id]) => {
        try {
          return {
            ok: true,
            value: (window as any).__editorTest__.approve_selected_ops(
              id,
              JSON.stringify([1]),
            ),
          };
        } catch (e) {
          return { ok: false, error: String(e) };
        }
      },
      [changeId],
    );
    expect(retry.ok).toBe(true);
    const retryValue = JSON.parse(
      (retry as { ok: true; value: string }).value,
    ) as { applied: number };
    expect(retryValue.applied).toBe(1);

    // AC#1 across retries: only the unrecoverable failed op remains pending.
    const afterRetry = await pendingSummaryById(page, changeId);
    expect(afterRetry).toBeTruthy();
    expect(afterRetry!["op_count"]).toBe(1);
    const remainingOps = await pendingOpsById(page, changeId);
    if (remainingOps !== null) {
      expect(remainingOps?.length).toBe(1);
      expect(remainingOps![0]).toMatchObject(OP_FAILING);
    }

    // The tail op's effect is observable in the scene.
    const snap = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_scene_snapshot()),
    );
    const names = snap.entities.map((e: { name: string }) => e.name).sort();
    expect(names).toEqual(["CreatedEntity", "RenamedE1"]);

    // Explicit rejection closes the loop: the pending corpus is empty again.
    await page.evaluate(
      ([id]) => (window as any).__editorTest__.reject_change_set(id),
      [changeId],
    );
    const finalPending = await pendingSummaryById(page, changeId);
    expect(finalPending).toBeUndefined();
  });
});
