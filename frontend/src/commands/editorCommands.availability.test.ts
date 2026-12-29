/**
 * TASK-759 (AC1) headless proof for editor-command availability
 * reasons: every descriptor declares *why* it is unavailable, in
 * parity with `isAvailable`, so the command palette can explain
 * requirements instead of offering inert destinations.
 *
 * Compiled and run by the shared Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs --profile quick`,
 * pinned in its quick profile — same harness as the other proofs).
 */

import {
  buildEditorCommands,
  findEditorCommand,
  type EditorCommandDeps,
} from "./editorCommands";

let assertions = 0;
function check(label: string, condition: boolean): void {
  assertions += 1;
  if (!condition) {
    throw new Error(`assertion failed: ${label}`);
  }
}
function eq(label: string, actual: unknown, expected: unknown): void {
  assertions += 1;
  if (!Object.is(actual, expected)) {
    throw new Error(
      `assertion failed: ${label}: expected ${String(expected)}, got ${String(actual)}`,
    );
  }
}

function makeDeps(
  overrides: Partial<EditorCommandDeps> = {},
): EditorCommandDeps {
  const noop = async () => undefined;
  return {
    editorMode: "scene",
    selectedEntityId: "entity-1",
    selectedIds: new Set(["entity-1"]),
    logState: { can_undo: true, can_redo: true },
    assetLogState: { can_undo: true, can_redo: true },
    engineReady: true,
    handlers: {
      handleUndo: noop,
      handleRedo: noop,
      handleAssetUndo: noop,
      handleAssetRedo: noop,
      handleDeleteEntity: noop,
      handleDeleteEntities: noop,
      handleNewScene: noop,
      handleLoad: noop,
      handleToggleAI: noop,
      handleCreateEntity: noop,
    },
    onExportRust: noop,
    ...overrides,
  };
}

/** Parity: a reason exists exactly when unavailable. */
function checkParity(label: string, deps: EditorCommandDeps): void {
  for (const cmd of buildEditorCommands(deps)) {
    const reason = cmd.unavailableReason?.();
    if (cmd.isAvailable()) {
      eq(`${label}/${cmd.id} available → no reason`, reason, undefined);
    } else {
      check(
        `${label}/${cmd.id} unavailable → reason: ${reason ?? "(none)"}`,
        typeof reason === "string" && reason.length > 0,
      );
    }
  }
}

async function main(): Promise<void> {
  // Ready scene with selection and history: everything available.
  checkParity("ready-scene", makeDeps());

  // Engine boot: every descriptor unavailable, engine reason.
  const boot = buildEditorCommands(makeDeps({ engineReady: false }));
  for (const cmd of boot) {
    eq(
      `boot/${cmd.id} reason`,
      cmd.unavailableReason?.(),
      "Engine is not ready yet",
    );
  }
  checkParity("boot", makeDeps({ engineReady: false }));

  // No selection: delete explains its requirement; others unaffected.
  const noSelection = buildEditorCommands(
    makeDeps({ selectedEntityId: null, selectedIds: new Set() }),
  );
  eq(
    "delete/no-selection",
    findEditorCommand(noSelection, "edit.delete")?.unavailableReason?.(),
    "Select an entity first",
  );
  checkParity(
    "no-selection",
    makeDeps({ selectedEntityId: null, selectedIds: new Set() }),
  );

  // Empty scene history: undo/redo explain; run stays a no-op guard.
  const emptyLog = makeDeps({
    logState: { can_undo: false, can_redo: false },
  });
  eq(
    "undo/empty",
    findEditorCommand(
      buildEditorCommands(emptyLog),
      "edit.undo",
    )?.unavailableReason?.(),
    "Nothing to undo",
  );
  eq(
    "redo/empty",
    findEditorCommand(
      buildEditorCommands(emptyLog),
      "edit.redo",
    )?.unavailableReason?.(),
    "Nothing to redo",
  );
  checkParity("empty-log", emptyLog);

  // Non-scene mode: Add Entity is Scene-only.
  const logicMode = makeDeps({ editorMode: "logic" });
  eq(
    "new-entity/logic",
    findEditorCommand(
      buildEditorCommands(logicMode),
      "edit.new-entity",
    )?.unavailableReason?.(),
    "Available in Scene mode only",
  );
  checkParity("logic", logicMode);

  console.log(`editorCommands.availability: ${assertions} assertions passed`);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
