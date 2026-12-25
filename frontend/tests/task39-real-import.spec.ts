/**
 * task39-real-import.spec.ts — real WASM import path (no fake success).
 *
 * - A real LDtk fixture imported through the bridge queues verifiable
 *   operations (`op_count > 0`) under the real importer id.
 * - An unknown kind and a custom importer registration are rejected with a
 *   visible `Unsupported:` error — never an empty successful ChangeSet.
 * - Reimport after an editor-owned edit queues for review (`queued`) and
 *   leaves the prior sidecar untouched.
 */

import { test, expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import path from "node:path";

const LDTK_FIXTURE = path.join(
  process.cwd(),
  "..",
  "tests",
  "fixtures",
  "ldtk",
  "sample.ldtk",
);

function fixtureB64(): string {
  return readFileSync(LDTK_FIXTURE).toString("base64");
}

async function gotoEditor(page: import("@playwright/test").Page) {
  await page.goto("/");
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__?.import_external_source_wasm ===
        "function",
    undefined,
    { timeout: 60_000 },
  );
}

test.describe("TASK-39 real WASM import", { tag: ["@full"] }, () => {
  test("real LDtk fixture import queues verifiable ops under the real importer", async ({
    page,
  }) => {
    await gotoEditor(page);
    const b64 = fixtureB64();
    const result = await page.evaluate(async (bytesB64) => {
      const bridge = window as unknown as {
        import_external_source_wasm: (
          kind: string,
          sourceUri: string,
          bytesB64: string,
          target: string,
        ) => Promise<string>;
      };
      const raw = await (bridge as any).__editorTest__.import_external_source_wasm(
        "Ldtk",
        "task39/world_1.ldtk",
        bytesB64,
        "levels/task39/world_1.json",
      );
      return JSON.parse(raw) as Record<string, unknown>;
    }, b64);

    expect(result.importer_id).toBe("builtin.ldtk");
    expect(typeof result.op_count).toBe("number");
    expect(result.op_count as number).toBeGreaterThan(0);
    expect(typeof result.change_set_id).toBe("string");
    expect(result.sidecar_path).toBe("levels/task39/world_1.json.meta.json");
  });

  test("unknown kind is rejected with Unsupported, never fake success", async ({
    page,
  }) => {
    await gotoEditor(page);
    const error = await page.evaluate(async (bytesB64) => {
      const bridge = window as unknown as {
        import_external_source_wasm: (
          kind: string,
          sourceUri: string,
          bytesB64: string,
          target: string,
        ) => Promise<string>;
      };
      try {
        await (bridge as any).__editorTest__.import_external_source_wasm(
          "BogusFormat",
          "task39/bogus.zzz",
          bytesB64,
          "levels/task39/bogus.json",
        );
        return null;
      } catch (e) {
        return String(e);
      }
    }, fixtureB64());

    expect(error).not.toBeNull();
    expect(error).toContain("Unsupported");
  });

  test("custom importer registration is rejected with Unsupported", async ({
    page,
  }) => {
    await gotoEditor(page);
    const error = await page.evaluate(async () => {
      const bridge = window as unknown as {
        register_importer_wasm: (json: string) => Promise<string>;
      };
      const manifest = JSON.stringify({
        id: "custom.bogus",
        kind: { custom: "bogus" },
        supported_versions: {
          min: { major: 1, minor: 0, patch: 0 },
          max: { major: 1, minor: 0, patch: 0 },
        },
        display_name: "Bogus",
      });
      try {
        await (bridge as any).__editorTest__.register_importer_wasm(manifest);
        return null;
      } catch (e) {
        return String(e);
      }
    });

    expect(error).not.toBeNull();
    expect(error).toContain("Unsupported");
    expect(error).toContain("custom.bogus");
  });

  test("reimport with editor-owned conflict queues for review and preserves sidecar", async ({
    page,
  }) => {
    await gotoEditor(page);
    const b64 = fixtureB64();
    const outcome = await page.evaluate(async (bytesB64) => {
      const w = window as unknown as Record<string, (...args: never[]) => Promise<string>>;
      const rehydrate = async () => {
        const t = w.__editorTest__ as unknown as
          | { rehydrateProjectStore?: () => Promise<unknown> }
          | undefined;
        if (!t?.rehydrateProjectStore)
          throw new Error("rehydrateProjectStore test bridge missing");
        await t.rehydrateProjectStore();
      };
      const target = "levels/task39/reimport.json";
      const sidecarPath = `${target}.meta.json`;
      const sourceUri = "task39/reimport.ldtk";

      // Import v1: writes the provenance sidecar with SourceOwned mappings.
      await (w as any).__editorTest__.import_external_source_wasm(
        "Ldtk" as never,
        sourceUri as never,
        bytesB64 as never,
        target as never,
      );

      // The sidecar lands in OPFS async; rehydrate the in-memory mirror so
      // the port reads below observe it.
      await rehydrate();

      // Simulate prior editor editing: claim ownership in the sidecar.
      // get_external_source_wasm takes the resource ref (it appends
      // ".meta.json" itself).
      const sidecarRaw = await (w as any).__editorTest__.get_external_source_wasm(target as never);
      const sidecar = JSON.parse(sidecarRaw) as {
        mappings: Array<Record<string, unknown>>;
      };
      for (const m of sidecar.mappings) m.ownership = "editor_owned";
      const editedSidecar = JSON.stringify(sidecar);

      const save = w.opfs_save_file as unknown as (
        path: string,
        content: string,
      ) => Promise<unknown>;
      await save(sidecarPath, editedSidecar);

      // Stage changed source bytes (fixture + trailing newline: different
      // fingerprint, still valid JSON for the parser).
      const sourceText = atob(bytesB64 as unknown as string);
      await save(sourceUri, `${sourceText}\n`);
      await rehydrate();

      // Reimport with changed bytes.
      const reimportRaw = await (w as any).__editorTest__.reimport_external_source_wasm(sourceUri as never);
      const reimport = JSON.parse(reimportRaw) as Record<string, unknown>;
      const sidecarAfter = await (w as any).__editorTest__.get_external_source_wasm(target as never);
      return { reimport, sidecarAfter, editedSidecar };
    }, b64);

    expect((outcome.reimport as { status?: string }).status).toBe("queued");
    // Prior editing preserved: sidecar still carries the editor-owned edit.
    expect(outcome.sidecarAfter).toBe(outcome.editedSidecar);
  });
});
