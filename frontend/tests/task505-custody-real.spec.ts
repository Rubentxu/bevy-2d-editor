/**
 * TASK-505 — real consumer witness: pending-custody recovery surface
 * over the current WASM artifact through the real bridge
 * (`window.__editorTest__` mirror of the internal registry).
 *
 * What this proves (real WASM, no GPU-dependent logic): the custody
 * bindings are registered by engine-bridge only because the loaded
 * module exposes them; `get_pending_custody_status` answers the
 * typed clear state; `restore_pending_detached_focus` with nothing
 * pending answers clear and changes NOTHING (snapshot, revision
 * token and operation log byte-identical); editing flows normally
 * while custody is clear (a real dispatch lands and advances the
 * revision/log exactly once).
 *
 * What it deliberately does NOT claim: a pending-custody landing in
 * WASM. Forcing a write-back failure (the only producer of pending
 * custody) needs a poisoned/contended session lock mid-operation —
 * not reachable from the GUI. The pending landing, retained-custody
 * and preview-flag contracts are covered by the native Rust suite
 * (`task481_focus_custody`) and the consumer pending logic by the
 * controlled-gateway Node proof (scene-state-controller.test.ts).
 *
 * Run (own port 53185, shared :5173 untouched):
 *   ./node_modules/.bin/playwright test \
 *     tests/task505-custody-real.spec.ts \
 *     --config=playwright.task505.config.ts
 */
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const ROOT = "t505-root";
const NEW_ID = "t505-new";

function log505(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK505[${name}] ` + JSON.stringify(data));
}

/** Identify the exact WASM artifact under test (sha256 + size). */
function wasmArtifactId(): Record<string, unknown> {
  const rel = "src/wasm/editor_application_bg.wasm";
  const abs = resolve(process.cwd(), rel);
  if (!existsSync(abs)) return { present: false, path: rel };
  const buf = readFileSync(abs);
  return {
    present: true,
    path: rel,
    bytes: buf.byteLength,
    sha256: createHash("sha256").update(buf).digest("hex"),
  };
}

type BridgeState = {
  snapshot: { entities: Array<{ id: string }> } | null;
  revision: string;
  log: Record<string, unknown>;
};

async function bridgeState(page: Page): Promise<BridgeState> {
  return page.evaluate(() => {
    const t: any = (window as any).__editorTest__;
    const parse = (v: unknown) => (typeof v === "string" ? JSON.parse(v) : v);
    return {
      snapshot: parse(t.get_scene_snapshot()),
      revision: t.get_scene_revision() as string,
      log: parse(t.get_log_state()) as Record<string, unknown>,
    };
  });
}

async function loadScene(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.dispatch_command ===
        "function" &&
      typeof (window as any).__editorTest__.get_pending_custody_status ===
        "function" &&
      typeof (window as any).__editorTest__.restore_pending_detached_focus ===
        "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate(
    (args) => {
      (window as any).__editorTest__.load_scene_json(JSON.stringify(args));
    },
    {
      version: "0.1",
      scene_id: "task505-custody",
      name: "TASK-505 custody probe",
      entities: [
        { id: ROOT, name: "T505 Root", parent: null, components: [] },
      ],
    },
  );
  await expect
    .poll(
      async () =>
        (await bridgeState(page)).snapshot?.entities.map((e) => e.id),
      { timeout: 10_000, message: "loaded scene snapshot ids" },
    )
    .toEqual([ROOT]);
}

test.describe("TASK-505 custody surface over current WASM artifact", () => {
  log505("artifact", wasmArtifactId());

  test("bindings registered, status/restore clear, nothing changes, editing flows", async ({
    page,
  }) => {
    await loadScene(page);
    const before = await bridgeState(page);
    log505("before", { revision: before.revision, log: before.log });

    const custody = await page.evaluate(() => {
      const t: any = (window as any).__editorTest__;
      const parse = (v: unknown) =>
        typeof v === "string" ? JSON.parse(v) : v;
      return {
        status: parse(t.get_pending_custody_status()),
        restored: parse(t.restore_pending_detached_focus()),
        statusAfter: parse(t.get_pending_custody_status()),
      };
    });
    log505("custody", custody);
    expect(custody.status).toEqual({ custody: "clear" });
    expect(custody.restored).toEqual({ custody: "clear" });
    expect(custody.statusAfter).toEqual({ custody: "clear" });

    const afterRestore = await bridgeState(page);
    expect(afterRestore.snapshot, "clear restore: document unchanged").toEqual(
      before.snapshot,
    );
    expect(afterRestore.revision, "clear restore: revision unchanged").toBe(
      before.revision,
    );
    expect(afterRestore.log, "clear restore: log unchanged").toEqual(
      before.log,
    );

    // Editing flows while custody is clear: one dispatch, one revision bump.
    await page.evaluate(
      (cmd) => {
        (window as any).__editorTest__.dispatch_command(
          JSON.stringify({
            command: cmd,
            metadata: { authorship: "test", timestamp: 0 },
          }),
        );
      },
      {
        type: "CreateEntity",
        id: NEW_ID,
        name: "T505 New",
        components: [{ type_id: "editor.Name", values: { name: "T505 New" } }],
      },
    );
    const afterDispatch = await bridgeState(page);
    log505("after-dispatch", {
      revision: afterDispatch.revision,
      log: afterDispatch.log,
      ids: afterDispatch.snapshot?.entities.map((e) => e.id),
    });
    expect(
      afterDispatch.snapshot?.entities.map((e) => e.id),
    ).toContain(NEW_ID);
    const m = /^(\d+):(.*)$/.exec(before.revision);
    expect(m, "base revision token shape").not.toBeNull();
    expect(afterDispatch.revision).toBe(
      `${Number(m![1]) + 1}:${m![2]}`,
    );
    expect(afterDispatch.log).toMatchObject({ size: 1, cursor: 0 });

    const statusAfterDispatch = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_pending_custody_status();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(statusAfterDispatch).toEqual({ custody: "clear" });
  });
});
