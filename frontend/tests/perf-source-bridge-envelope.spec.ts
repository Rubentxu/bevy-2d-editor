/**
 * TASK-122 probe — source-file WASM bridges must return a readable
 * OpfsResult envelope.
 *
 * Before the fix the source bridges serialized the envelope with
 * `serde_wasm_bindgen::to_value(&serde_json::Value)`, which arrives in
 * JS as a `Map`: `JSON.stringify(raw)` is `"{}"`, `raw.ok`/`raw.value`
 * are `undefined`, and the envelope looks empty even though the files
 * are present in OPFS. This spec writes .rs files, proves they exist
 * (OPFS walk + read-back), then asserts `list_source_files` returns a
 * plain readable `{ ok: true, value: [...] }` envelope with the real
 * entries. It also pins the sibling source bridges (read/create/
 * delete/write) to the same readable-envelope contract.
 */

import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

test.describe(
  "TASK-122 — source bridge envelope",
  { tag: ["@performance", "@full"] },
  () => {
    test("list_source_files returns readable envelope with real entries", async ({
      page,
    }) => {
      await page.goto("/");
      await waitForEditorReady(page);

      const probe = await page.evaluate(async () => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const w = window as any;
        const describe = (label: string, raw: unknown) => {
          const isMap = raw instanceof Map;
          let mapInfo: string | null = null;
          if (isMap) {
            const entries = [...(raw as Map<unknown, unknown>).entries()];
            mapInfo = entries
              .map(([k, v]) => {
                const val = Array.isArray(v)
                  ? `array(len=${v.length})`
                  : typeof v;
                return `${String(k)}:${val}`;
              })
              .join(", ");
          }
          return {
            label,
            type: typeof raw,
            ctor: (raw as { constructor?: { name?: string } })?.constructor
              ?.name,
            isMap,
            json: (() => {
              try {
                return JSON.stringify(raw)?.slice(0, 400);
              } catch {
                return "<unstringifiable>";
              }
            })(),
            ownKeys: raw && typeof raw === "object" ? Object.keys(raw) : [],
            // Direct property reads (what perf-project-source-listing does):
            directOk: (raw as { ok?: unknown })?.ok,
            directValueIsArray: Array.isArray(
              (raw as { value?: unknown })?.value,
            ),
            directValueLen: Array.isArray((raw as { value?: unknown })?.value)
              ? ((raw as { value: unknown[] }).value).length
              : null,
            mapInfo,
          };
        };

        const parseLoose = (raw: unknown): unknown =>
          typeof raw === "string" ? JSON.parse(raw) : raw;

        // Write 3 source files (ids are paths without extension).
        const writes = [];
        for (const id of ["task122/a", "task122/b", "src/main"]) {
          const raw = await (w as any).__editorTest__.write_source_file(id, "// probe\n");
          const parsed = parseLoose(raw) as { ok?: unknown };
          writes.push({
            ...describe(`write:${id}`, raw),
            parsedOk: parsed?.ok,
          });
        }

        // Prove OPFS presence: walk the real OPFS root recursively and
        // collect every file path (the bridge may nest below root).
        let opfsSources: string[] = [];
        try {
          const root = await navigator.storage.getDirectory();
          const walk = async (
            dir: FileSystemDirectoryHandle,
            prefix: string,
          ): Promise<string[]> => {
            const out: string[] = [];
            // eslint-disable-next-line @typescript-eslint/no-explicit-any
            for await (const entry of (dir as any).values()) {
              const p = `${prefix}${entry.name}`;
              if (entry.kind === "directory")
                out.push(...(await walk(entry, `${p}/`)));
              else out.push(p);
            }
            return out;
          };
          opfsSources = await walk(root, "");
        } catch (e) {
          opfsSources = [`<opfs walk failed: ${String(e)}>`];
        }

        const listRaw = await (w as any).__editorTest__.list_source_files();
        const readRaw = await (w as any).__editorTest__.read_source_file("task122/a");
        const createRaw = await (w as any).__editorTest__.create_source_file("task122/created", "created.rs");
        const deleteRaw = await (w as any).__editorTest__.delete_source_file("task122/created");

        // Parse exactly like a plain consumer: string -> JSON, else raw.
        const parse = (raw: unknown) =>
          typeof raw === "string" ? JSON.parse(raw) : raw;
        const listParsed = parse(listRaw) as {
          ok?: boolean;
          value?: Array<{ id: string; path: string; name: string }>;
          error?: string;
        };
        const readParsed = parse(readRaw) as {
          ok?: boolean;
          value?: string;
          error?: string;
        };
        const createParsed = parse(createRaw) as {
          ok?: boolean;
          value?: { id: string; path: string; name: string };
          error?: string;
        };
        const deleteParsed = parse(deleteRaw) as {
          ok?: boolean;
          error?: string;
        };

        // If the envelope arrived as a Map, recover the listed ids from
        // the Map entries to prove what the backend actually derived.
        let mapListedIds: unknown = null;
        if (listRaw instanceof Map) {
          const v = (listRaw as Map<unknown, unknown>).get("value");
          if (Array.isArray(v)) {
            mapListedIds = v.map((el) => {
              if (el instanceof Map)
                return {
                  id: el.get("id"),
                  path: el.get("path"),
                  name: el.get("name"),
                };
              return el;
            });
          }
        }

        return {
          writes,
          opfsSources,
          mapListedIds,
          listDiag: describe("list_source_files", listRaw),
          readDiag: describe("read_source_file", readRaw),
          createDiag: describe("create_source_file", createRaw),
          deleteDiag: describe("delete_source_file", deleteRaw),
          listOk: listParsed?.ok,
          listError: listParsed?.error,
          listValue: listParsed?.value ?? null,
          readOk: readParsed?.ok,
          readValue: readParsed?.value ?? null,
          createOk: createParsed?.ok,
          createValue: createParsed?.value ?? null,
          deleteOk: deleteParsed?.ok,
        };
      });

      // eslint-disable-next-line no-console
      console.log("TASK-122 probe:\n" + JSON.stringify(probe, null, 2));

      // Files really landed in OPFS sources/ before listing.
      expect(probe.opfsSources.some((p) => p.endsWith("task122/a.rs"))).toBe(true);
      expect(probe.opfsSources.some((p) => p.endsWith("task122/b.rs"))).toBe(true);
      expect(probe.opfsSources.some((p) => p.endsWith("src/main.rs"))).toBe(true);

      // The envelope must be readable without Map normalization.
      expect(probe.listOk).toBe(true);
      expect(Array.isArray(probe.listValue)).toBe(true);
      const listed = probe.listValue ?? [];
      expect(listed.length).toBeGreaterThanOrEqual(3);
      const ids = listed.map((f) => f.id);
      expect(ids.some((id) => id.includes("task122/a"))).toBe(true);
      expect(ids.some((id) => id.includes("task122/b"))).toBe(true);
      expect(ids.some((id) => id.includes("src/main"))).toBe(true);
      // Ids must not carry the OPFS "sources/" prefix (backend derives
      // them relative to sources/, like list_asset_files does).
      expect(ids.every((id) => !id.startsWith("sources/"))).toBe(true);
      for (const f of listed) {
        expect(typeof f.name).toBe("string");
        expect(f.name.length).toBeGreaterThan(0);
      }

      // Siblings share the same readable-envelope contract.
      expect(probe.readOk).toBe(true);
      expect(probe.readValue).toContain("probe");
      expect(probe.createOk).toBe(true);
      expect(probe.createValue?.id).toContain("task122/created");
      expect(probe.deleteOk).toBe(true);
      for (const w of probe.writes) {
        expect(w.parsedOk).toBe(true);
      }
    });
  },
);
