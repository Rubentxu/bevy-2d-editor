/**
 * Headless node proof for scene-list reconciliation (TASK-493,
 * R11-D): the first save must be confirmed by the REGISTERED
 * identity returned by the backend, never inferred from the
 * working title, and the resulting observation must be coherent
 * (one registered tab, dirty cleared, saved revision).
 *
 * What is real: `reconcileSceneList`, `canDirectSave` and
 * `confirmSavedScene` from ./scene-list-reconciliation — the exact
 * functions `useScenes.refresh` and `useSceneHandlers`
 * (saveSceneByName / Ctrl+S / save-and-switch) consume.
 *
 * Matrix:
 * - registered by backend current id; registered by snapshot
 *   scene_id used as registry key.
 * - duplicate title preexisting: continuity keeps the provisional
 *   twin distinct (never adopted by name); first observation only
 *   display-anchors and never direct-saves.
 * - two ids sharing one title: never chosen by heuristic.
 * - post-load_project anchor (TASK-454): single tab, no twin.
 * - refresh out of order during save: a pre-save provisional
 *   observation does not confirm; the trailing registered
 *   observation does.
 * - save confirmation refuses stale/error, absent identity and
 *   dirty-after-save (edited during save).
 */

import {
  canDirectSave,
  confirmSavedScene,
  confirmSaveReceipt,
  reconcileSceneList,
  type RegisteredSceneLike,
  type SaveSceneReceiptLike,
} from "./scene-list-reconciliation";

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

function reg(id: string, name = id, is_dirty = false): RegisteredSceneLike {
  return { id, name, is_dirty, is_active: false };
}

// ── 1. registered by backend current id ───────────────────────────────
{
  const out = reconcileSceneList({
    registered: [reg("A"), reg("B")],
    registryCurrentId: "B",
    snapshot: { name: "B", sceneId: "internal-b" },
    previousProvisionalId: null,
  });
  eq(out.currentId, "B", "registered: backend current id selects the entry");
  eq(out.currentKind, "registered", "registered: kind is id-verified");
  eq(out.scenes.length, 2, "registered: no synthetic tab appended");
  check(canDirectSave(out.currentKind), "registered: direct save allowed");
}

// ── 2. registered by snapshot scene_id used as registry key ──────────
{
  const out = reconcileSceneList({
    registered: [reg("A"), reg("internal-a", "Pretty Name")],
    registryCurrentId: "gone",
    snapshot: { name: "Pretty Name", sceneId: "internal-a" },
    previousProvisionalId: null,
  });
  eq(
    out.currentId,
    "internal-a",
    "by scene_id: snapshot internal id matches a key",
  );
  eq(out.currentKind, "registered", "by scene_id: kind is id-verified");
}

// ── 3. fresh editor: empty registry, provisional doc ─────────────────
{
  const out = reconcileSceneList({
    registered: [],
    registryCurrentId: null,
    snapshot: { name: "Default Scene", sceneId: "doc-1" },
    previousProvisionalId: null,
  });
  eq(
    out.currentKind,
    "provisional",
    "fresh: pre-first-save doc is provisional",
  );
  eq(out.currentId, "doc-1", "fresh: synthetic id is the snapshot scene_id");
  eq(
    out.scenes[0]?.provisional,
    true,
    "fresh: tab carries the provisional discriminant",
  );
  check(
    !canDirectSave(out.currentKind),
    "fresh: no direct save (naming modal)",
  );
}

// ── 4. duplicate title preexisting + continuity: never adopted ───────
{
  const out = reconcileSceneList({
    registered: [reg("Dup")],
    registryCurrentId: "S1",
    snapshot: { name: "Dup", sceneId: "S1" },
    previousProvisionalId: "S1",
  });
  eq(
    out.currentKind,
    "provisional",
    "duplicate+continuity: provisional twin kept distinct",
  );
  eq(
    out.currentId,
    "S1",
    "duplicate+continuity: current stays the synthetic id",
  );
  eq(
    out.scenes.length,
    2,
    "duplicate+continuity: registered Dup plus provisional twin",
  );
  check(
    !canDirectSave(out.currentKind),
    "duplicate+continuity: twin cannot direct-save",
  );
}

// ── 5. duplicate title, first observation: display anchor only ───────
{
  const out = reconcileSceneList({
    registered: [reg("Dup")],
    registryCurrentId: "S1",
    snapshot: { name: "Dup", sceneId: "S1" },
    previousProvisionalId: null,
  });
  eq(
    out.currentKind,
    "nameAnchored",
    "duplicate-first: anchored for display only",
  );
  eq(
    out.scenes.length,
    1,
    "duplicate-first: no twin tab (TASK-454 layout preserved)",
  );
  check(
    !canDirectSave(out.currentKind),
    "duplicate-first: destination never inferred by name",
  );
}

// ── 6. two ids, one title: no heuristic choice ───────────────────────
{
  const out = reconcileSceneList({
    registered: [reg("a", "Dup"), reg("b", "Dup")],
    registryCurrentId: "S1",
    snapshot: { name: "Dup", sceneId: "S1" },
    previousProvisionalId: null,
  });
  eq(
    out.currentKind,
    "provisional",
    "ambiguous titles: provisional, no entry picked",
  );
  eq(out.currentId, "S1", "ambiguous titles: current is the synthetic id");
  eq(
    out.scenes.length,
    3,
    "ambiguous titles: both registered entries plus twin",
  );
}

// ── 7. post-load_project anchor: one tab, no twin ────────────────────
{
  const out = reconcileSceneList({
    registered: [reg("Level 1")],
    registryCurrentId: "internal-9",
    snapshot: { name: "Level 1", sceneId: "internal-9" },
    previousProvisionalId: null,
  });
  eq(out.currentKind, "nameAnchored", "post-load: nameAnchored display anchor");
  eq(out.scenes.length, 1, "post-load: exactly one tab for the open scene");
  eq(
    out.scenes[0]?.nameAnchored,
    true,
    "post-load: anchor marked on the entry",
  );
}

// ── 8. unregistered doc beside other scenes (no name match) ──────────
{
  const out = reconcileSceneList({
    registered: [reg("A"), reg("B")],
    registryCurrentId: "S9",
    snapshot: { name: "FreshTwin", sceneId: "S9" },
    previousProvisionalId: null,
  });
  eq(
    out.currentKind,
    "provisional",
    "twin beside registry: provisional distinct tab",
  );
  eq(
    out.scenes.length,
    3,
    "twin beside registry: A, B and the provisional tab",
  );
}

// ── 9. backend current now registered wins over stale continuity ─────
{
  const out = reconcileSceneList({
    registered: [reg("A")],
    registryCurrentId: "A",
    snapshot: { name: "Dup", sceneId: "S1" },
    previousProvisionalId: "S1",
  });
  eq(
    out.currentKind,
    "registered",
    "registered wins: backend pointer outranks continuity",
  );
  eq(out.currentId, "A", "registered wins: current is the registered id");
  eq(
    out.scenes.length,
    1,
    "registered wins: provisional twin gone after registration",
  );
}

// ── 10. fallbacks: no snapshot ────────────────────────────────────────
{
  const orphan = reconcileSceneList({
    registered: [reg("A")],
    registryCurrentId: "missing",
    snapshot: null,
    previousProvisionalId: null,
  });
  eq(
    orphan.currentKind,
    "provisional",
    "no-snapshot orphan current: synthetic tab kept",
  );
  eq(orphan.currentId, "missing", "no-snapshot orphan current: id preserved");

  const none = reconcileSceneList({
    registered: [reg("A")],
    registryCurrentId: null,
    snapshot: null,
    previousProvisionalId: null,
  });
  eq(none.currentKind, "none", "no-snapshot no-current: kind none");
  eq(none.currentId, null, "no-snapshot no-current: currentId null");
  eq(none.scenes.length, 1, "no-snapshot no-current: registry rendered as-is");
}

// ── 11. snapshot name only (no internal id) ──────────────────────────
{
  const out = reconcileSceneList({
    registered: [],
    registryCurrentId: null,
    snapshot: { name: "OnlyName" },
    previousProvisionalId: null,
  });
  eq(out.currentKind, "provisional", "name-only snapshot: provisional");
  eq(
    out.currentId,
    "OnlyName",
    "name-only snapshot: synthetic id falls back to name",
  );
}

// ── 12. refresh out of order during save: late observation wins ──────
{
  // Pre-save observation (triggered before the save): provisional.
  const before = reconcileSceneList({
    registered: [],
    registryCurrentId: "doc-7",
    snapshot: { name: "Working Title", sceneId: "doc-7" },
    previousProvisionalId: "doc-7",
  });
  eq(
    confirmSavedScene(
      { scenes: before.scenes, error: null, stale: false },
      "Chosen493",
    ),
    { confirmed: false, cause: "not-registered" },
    "out-of-order: pre-save provisional observation never confirms",
  );

  // Trailing observation after save+load_project+switch-commit.
  const after = reconcileSceneList({
    registered: [reg("Chosen493")],
    registryCurrentId: "Chosen493",
    snapshot: { name: "Chosen493", sceneId: "doc-7" },
    previousProvisionalId: "doc-7",
  });
  eq(
    after.currentKind,
    "registered",
    "out-of-order: trailing read observes registered id",
  );
  eq(
    confirmSavedScene(
      { scenes: after.scenes, error: null, stale: false },
      "Chosen493",
    ),
    { confirmed: true, registeredId: "Chosen493" },
    "out-of-order: confirmation binds the registered id, one clean tab",
  );
}

// ── 13. confirmSavedScene refusals ────────────────────────────────────
{
  const clean = [reg("A")];
  eq(
    confirmSavedScene({ scenes: clean, error: null, stale: true }, "A"),
    { confirmed: false, cause: "stale-or-error" },
    "confirm: stale observation refuses",
  );
  eq(
    confirmSavedScene({ scenes: clean, error: "boom", stale: false }, "A"),
    { confirmed: false, cause: "stale-or-error" },
    "confirm: error observation refuses",
  );
  eq(
    confirmSavedScene(
      {
        scenes: [{ id: "A", is_dirty: false, provisional: true }],
        error: null,
        stale: false,
      },
      "A",
    ),
    { confirmed: false, cause: "not-registered" },
    "confirm: provisional-only entry never confirms",
  );
  eq(
    confirmSavedScene(
      { scenes: [reg("A", "A", true)], error: null, stale: false },
      "A",
    ),
    { confirmed: false, cause: "dirty-after-save" },
    "confirm: edited during save (dirty again) refuses clean confirmation",
  );
  eq(
    confirmSavedScene(
      { scenes: clean, error: null, stale: false },
      "ByTitleOnly",
    ),
    { confirmed: false, cause: "not-registered" },
    "confirm: chosen name without registered id refuses",
  );
}

// ── 14. canDirectSave matrix ──────────────────────────────────────────
eq(
  [
    canDirectSave("registered"),
    canDirectSave("provisional"),
    canDirectSave("nameAnchored"),
    canDirectSave("none"),
  ],
  [true, false, false, false],
  "direct-save: only id-verified registered may skip the naming modal",
);

// ── 15. TASK-504 receipt confirmation (persisted, no reload) ────────
{
  const receipt = (
    over: Partial<SaveSceneReceiptLike> = {},
  ): SaveSceneReceiptLike => ({
    path: "scenes/A.scene.json",
    name: "A",
    sceneId: "scene-a",
    persistedRevision: 7,
    currentRevision: 7,
    currentSceneId: "scene-a",
    focusState: "current",
    ...over,
  });
  const obs = (
    scenes: RegisteredSceneLike[],
    error: string | null = null,
    stale = false,
  ) => ({ scenes, error, stale });

  eq(
    confirmSaveReceipt(receipt(), "A", obs([reg("A"), reg("B", "B", true)])),
    { confirmed: true, registeredId: "A", focusState: "current" },
    "receipt: current + registered clean confirms (other tab B dirty untouched by the verdict)",
  );
  eq(
    confirmSaveReceipt(receipt({ name: "Wrong" }), "A", obs([reg("A")])),
    { confirmed: false, cause: "receipt-mismatch" },
    "receipt: destination mismatch refuses",
  );
  eq(
    confirmSaveReceipt(receipt({ sceneId: "" }), "A", obs([reg("A")])),
    { confirmed: false, cause: "receipt-mismatch" },
    "receipt: missing persisted identity refuses",
  );
  eq(
    confirmSaveReceipt(
      receipt({ focusState: "advanced", currentRevision: 9 }),
      "A",
      obs([reg("A")]),
    ),
    { confirmed: false, cause: "draft-advanced" },
    "receipt: edited during write refuses as draft-advanced even when the entry reads clean",
  );
  eq(
    confirmSaveReceipt(receipt(), "A", obs([reg("A", "A", true)])),
    { confirmed: false, cause: "dirty-after-save" },
    "receipt: current but entry dirty again refuses",
  );
  eq(
    confirmSaveReceipt(receipt(), "A", obs([reg("B")])),
    { confirmed: false, cause: "not-registered" },
    "receipt: destination not observed registered refuses",
  );
  eq(
    confirmSaveReceipt(receipt(), "A", obs([reg("A")], "boom")),
    { confirmed: false, cause: "stale-or-error" },
    "receipt: observation error refuses",
  );
  eq(
    confirmSaveReceipt(receipt(), "A", obs([reg("A")], null, true)),
    { confirmed: false, cause: "stale-or-error" },
    "receipt: stale observation refuses",
  );
  eq(
    confirmSaveReceipt(
      receipt({
        focusState: "otherScene",
        currentSceneId: "scene-b",
        currentRevision: 3,
      }),
      "A",
      obs([reg("A"), reg("B", "B", true)]),
    ),
    { confirmed: true, registeredId: "A", focusState: "otherScene" },
    "receipt: switched during write still confirms the persisted scene; B dirty preserved",
  );
  eq(
    confirmSaveReceipt(
      receipt({ focusState: "none", currentSceneId: null, currentRevision: 0 }),
      "A",
      obs([reg("A")]),
    ),
    { confirmed: true, registeredId: "A", focusState: "none" },
    "receipt: unfocused after write still confirms the persisted scene",
  );
}

console.log(
  `scene-list-reconciliation: ${assertions}/${assertions} assertions passed`,
);
