import { test, expect } from "@playwright/test";
import {
  AssetInvalidJsonError,
  AssetNotFoundError,
  AssetNotOpenError,
} from "../src/services/asset-api";
import {
  LogicGraphInvalidJsonError,
  LogicGraphNotFoundError,
} from "../src/services/logic-api";
import {
  createAssetApiWithRecordingBridge,
  createFakeAssetApi,
  createRecordingBridgeCall as createAssetBridge,
} from "./helpers/asset-api-fake";
import {
  createFakeLogicApi,
  createLogicApiWithRecordingBridge,
  createRecordingBridgeCall as createLogicBridge,
} from "./helpers/logic-api-fake";

/**
 * TASK-18 — recording fakes for AssetApi + LogicApi (browser-free).
 *
 * AC1: each capacity's flow runs through the injectable typed backend
 *      behind the legacy façade (`listSceneAssets`/`openSceneAsset`/
 *      `saveSceneAsset`, `listLogicGraphAssets`/`openLogicGraphAsset`/
 *      `getActiveLogicGraph`). No component was rewired.
 * AC2: missing resource and invalid JSON reject with typed errors
 *      (`AssetNotFoundError`, `LogicGraphNotFoundError`, `*InvalidJson*`),
 *      never raw `SyntaxError`s or opaque strings. Rust evidence:
 *      editor-bevy throws JS strings — `"Asset not found: {id}"`,
 *      `"Parse error: {serde}"`, `"No asset open"`,
 *      `"Logic graph not found: {id}"`, `"No logic graph open"`.
 * AC3 (fake half): intent + bridge-call recording, typed errors, and
 *      post-success state are proven here without a browser. The
 *      complementary real-WASM half is `task18-asset-logic-api.spec.ts`.
 *
 * Falsation: the "feeds malformed JSON through the fake seam" tests
 *      below drive the REAL adapters with a malformed bridge string
 *      and assert the typed error class. Removing the adapter parse
 *      guard makes a raw `SyntaxError` escape instead and these tests
 *      fail on the `instanceof` / `not.toBeInstanceOf(SyntaxError)`
 *      assertions.
 *
 * Residual globals (deliberately NOT lifted by this slice):
 * - `scene-assets.ts`: create/rename/duplicate/delete/close,
 *   `getAssetDocumentJson`, `getSceneAssetCatalogJson` and
 *   `getAssetLogState` (still unguarded `JSON.parse`), dispatch/
 *   undo/redo, all Scene Instance + override + layer + preview
 *   exports, `exportAssetToBsn`, `fetchAssetForInstance` internals.
 * - `logic-graphs.ts`: `bindLogicInstance`, `unbindLogicInstance`,
 *   `setLogicFieldOverride` (direct `callBridge`, plain `Error`).
 *
 * Binding gate (the default `npx tsc --noEmit` only covers `src`):
 *   npx tsc --noEmit --strict --target ES2022 --module ESNext \
 *     --moduleResolution bundler --esModuleInterop --skipLibCheck \
 *     --forceConsistentCasingInFileNames \
 *     tests/helpers/asset-api-fake.ts tests/helpers/logic-api-fake.ts \
 *     tests/task18-asset-logic-fake.spec.ts \
 *     tests/task18-asset-logic-api.spec.ts
 *
 * Run (Node-only, no `page` fixture anywhere in this file):
 *   npx playwright test tests/task18-asset-logic-fake.spec.ts \
 *     --config=playwright.domain.config.ts
 */

const ASSET_ENTRY = {
  asset_id: "asset-1",
  logical_path: "characters/player",
  role: "actor",
  current_version: 1,
};

function assetDoc(overrides: Record<string, unknown> = {}) {
  return {
    asset_id: "asset-1",
    logical_path: "characters/player",
    role: "actor",
    version: 1,
    entities: [],
    relationships: [],
    exposed_properties: [],
    metadata: {},
    ...overrides,
  };
}

const LOGIC_ENTRY = {
  asset_id: "graph-1",
  logical_path: "logic/main",
  builtin: false,
  created_at: 1,
  updated_at: 1,
};

function logicGraph(overrides: Record<string, unknown> = {}) {
  return {
    asset_id: "graph-1",
    logical_path: "logic/main",
    version: 1,
    nodes: [],
    edges: [],
    ...overrides,
  };
}

test.describe("TASK-18 AssetApi fake", { tag: ["@domain"] }, () => {
  test("fake list filters by role and records intent", async () => {
    const fake = createFakeAssetApi({
      entries: [
        ASSET_ENTRY,
        { ...ASSET_ENTRY, asset_id: "asset-2", role: "level" },
      ],
    });
    const actors = await fake.list("actor");
    expect(actors.map((e) => e.asset_id)).toEqual(["asset-1"]);
    const all = await fake.list();
    expect(all).toHaveLength(2);
    expect(fake.calls.map((c) => c.method)).toEqual(["list", "list"]);
    expect(fake.calls[0].args).toEqual(["actor"]);
    expect(fake.calls[0].state).toBe("settled");
  });

  test("fake open+save roundtrip bumps version and records calls", async () => {
    const fake = createFakeAssetApi({
      entries: [ASSET_ENTRY],
      documents: { "asset-1": assetDoc() as never },
    });
    const opened = await fake.open("asset-1");
    expect(opened.asset_id).toBe("asset-1");
    expect(fake.activeAssetId).toBe("asset-1");

    const saved = await fake.save();
    expect(saved).toContain("characters/player");
    expect(saved).toContain("v2");

    const reopened = await fake.open("asset-1");
    expect(reopened.version).toBe(2);
    expect(fake.calls.map((c) => c.method)).toEqual(["open", "save", "open"]);
  });

  test("fake open of missing id rejects AssetNotFoundError, no active doc", async () => {
    const fake = createFakeAssetApi();
    const failure = await fake.open("ghost").catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(AssetNotFoundError);
    expect((failure as AssetNotFoundError).code).toBe("NOT_FOUND");
    expect((failure as AssetNotFoundError).assetId).toBe("ghost");
    expect(fake.activeAssetId).toBeNull();
    expect(fake.calls[0].error).toBe(failure);
  });

  test("fake save with nothing open rejects AssetNotOpenError", async () => {
    const fake = createFakeAssetApi();
    const failure = await fake.save().catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(AssetNotOpenError);
    expect((failure as AssetNotOpenError).code).toBe("NOT_OPEN");
  });

  test("real adapter + recording bridge: open parses JSON, records binding call", async () => {
    const bridge = createAssetBridge();
    bridge.queueValue("open_scene_asset", JSON.stringify(assetDoc()));
    const api = createAssetApiWithRecordingBridge(bridge);

    const doc = await api.open("asset-1");

    expect(doc.asset_id).toBe("asset-1");
    expect(bridge.calls).toHaveLength(1);
    expect(bridge.calls[0].name).toBe("open_scene_asset");
    expect(bridge.calls[0].args).toEqual(["asset-1"]);
    expect(bridge.calls[0].state).toBe("settled");
  });

  test("real adapter maps Rust 'Asset not found' string to AssetNotFoundError", async () => {
    const bridge = createAssetBridge();
    bridge.queueThrow("open_scene_asset", "Asset not found: ghost-9");
    const api = createAssetApiWithRecordingBridge(bridge);

    const failure = await api.open("ghost-9").catch((e: unknown) => e);

    expect(failure).toBeInstanceOf(AssetNotFoundError);
    expect((failure as AssetNotFoundError).name).toBe("AssetNotFoundError");
    expect((failure as AssetNotFoundError).code).toBe("NOT_FOUND");
    expect((failure as AssetNotFoundError).assetId).toBe("ghost-9");
    expect((failure as Error).message).toContain("ghost-9");
  });

  test("real adapter maps Rust 'Parse error' string to AssetInvalidJsonError", async () => {
    const bridge = createAssetBridge();
    bridge.queueThrow(
      "open_scene_asset",
      "Parse error: expected value at line 1",
    );
    const api = createAssetApiWithRecordingBridge(bridge);

    const failure = await api.open("asset-1").catch((e: unknown) => e);

    expect(failure).toBeInstanceOf(AssetInvalidJsonError);
    expect((failure as AssetInvalidJsonError).code).toBe("INVALID_JSON");
    expect((failure as Error).message).toContain("expected value");
  });

  test("falsation: malformed bridge JSON rejects AssetInvalidJsonError, not SyntaxError", async () => {
    const bridge = createAssetBridge();
    bridge.queueValue("open_scene_asset", "{not json");
    const api = createAssetApiWithRecordingBridge(bridge);

    const failure = await api.open("asset-1").catch((e: unknown) => e);

    expect(failure).toBeInstanceOf(AssetInvalidJsonError);
    expect(failure).not.toBeInstanceOf(SyntaxError);
    expect((failure as Error).name).toBe("AssetInvalidJsonError");
    expect((failure as Error).message).toContain("invalid JSON");
  });

  test("falsation: malformed list JSON rejects AssetInvalidJsonError, not SyntaxError", async () => {
    const bridge = createAssetBridge();
    bridge.queueValue("list_scene_assets", "[broken");
    const api = createAssetApiWithRecordingBridge(bridge);

    const failure = await api.list().catch((e: unknown) => e);

    expect(failure).toBeInstanceOf(AssetInvalidJsonError);
    expect(failure).not.toBeInstanceOf(SyntaxError);
    expect(bridge.calls[0].args).toEqual([null]);
  });

  test("real adapter save: success passthrough; 'No asset open' maps typed", async () => {
    const bridge = createAssetBridge();
    const api = createAssetApiWithRecordingBridge(bridge);
    bridge.queueValue("save_scene_asset", "Saved characters/player v2");
    await expect(api.save()).resolves.toBe("Saved characters/player v2");

    bridge.queueThrow("save_scene_asset", "No asset open");
    const failure = await api.save().catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(AssetNotOpenError);
  });

  test("unclassified bridge throws propagate unchanged (not swallowed)", async () => {
    const bridge = createAssetBridge();
    const api = createAssetApiWithRecordingBridge(bridge);
    bridge.queueThrow("open_scene_asset", "OPFS quota exceeded");
    await expect(api.open("asset-1")).rejects.toBe("OPFS quota exceeded");

    const missingBinding = new Error("open_scene_asset export not available");
    bridge.queueThrow("open_scene_asset", missingBinding);
    await expect(api.open("asset-1")).rejects.toBe(missingBinding);
  });

  test("real adapter exposes pending bridge call before settle", async () => {
    const bridge = createAssetBridge();
    const deferred = bridge.queueDeferred("open_scene_asset");
    const api = createAssetApiWithRecordingBridge(bridge);

    const promise = api.open("asset-1");
    await new Promise((r) => setTimeout(r, 0));
    expect(bridge.calls).toHaveLength(1);
    expect(bridge.calls[0].state).toBe("pending");
    expect(deferred.settled).toBe(false);

    deferred.resolve(JSON.stringify(assetDoc()));
    const doc = await promise;
    expect(doc.asset_id).toBe("asset-1");
    expect(bridge.calls[0].state).toBe("settled");
  });
});

test.describe("TASK-18 LogicApi fake", { tag: ["@domain"] }, () => {
  test("fake list returns seeded entries and records intent", async () => {
    const fake = createFakeLogicApi({ entries: [LOGIC_ENTRY] });
    const entries = await fake.list();
    expect(entries.map((e) => e.asset_id)).toEqual(["graph-1"]);
    expect(fake.calls.map((c) => c.method)).toEqual(["list"]);
  });

  test("fake open selects active graph; getActive returns it", async () => {
    const fake = createFakeLogicApi({
      entries: [LOGIC_ENTRY],
      graphs: { "graph-1": logicGraph() as never },
    });
    expect(await fake.getActive()).toBeNull();

    const opened = await fake.open("graph-1");
    expect(opened.asset_id).toBe("graph-1");
    expect(fake.activeAssetId).toBe("graph-1");

    const active = await fake.getActive();
    expect(active?.asset_id).toBe("graph-1");
    expect(fake.calls.map((c) => c.method)).toEqual([
      "getActive",
      "open",
      "getActive",
    ]);
  });

  test("fake open of missing id rejects LogicGraphNotFoundError", async () => {
    const fake = createFakeLogicApi();
    const failure = await fake.open("ghost").catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(LogicGraphNotFoundError);
    expect((failure as LogicGraphNotFoundError).code).toBe("NOT_FOUND");
    expect((failure as LogicGraphNotFoundError).assetId).toBe("ghost");
    expect(fake.activeAssetId).toBeNull();
  });

  test("real adapter + recording bridge: open parses JSON, records binding call", async () => {
    const bridge = createLogicBridge();
    bridge.queueValue("open_logic_graph_asset", JSON.stringify(logicGraph()));
    const api = createLogicApiWithRecordingBridge(bridge);

    const graph = await api.open("graph-1");

    expect(graph.asset_id).toBe("graph-1");
    expect(bridge.calls).toHaveLength(1);
    expect(bridge.calls[0].name).toBe("open_logic_graph_asset");
    expect(bridge.calls[0].args).toEqual(["graph-1"]);
  });

  test("real adapter maps Rust 'Logic graph not found' string to typed error", async () => {
    const bridge = createLogicBridge();
    bridge.queueThrow(
      "open_logic_graph_asset",
      "Logic graph not found: ghost-7",
    );
    const api = createLogicApiWithRecordingBridge(bridge);

    const failure = await api.open("ghost-7").catch((e: unknown) => e);

    expect(failure).toBeInstanceOf(LogicGraphNotFoundError);
    expect((failure as LogicGraphNotFoundError).name).toBe(
      "LogicGraphNotFoundError",
    );
    expect((failure as LogicGraphNotFoundError).code).toBe("NOT_FOUND");
    expect((failure as LogicGraphNotFoundError).assetId).toBe("ghost-7");
  });

  test("falsation: malformed open JSON rejects LogicGraphInvalidJsonError, not SyntaxError", async () => {
    const bridge = createLogicBridge();
    bridge.queueValue("open_logic_graph_asset", "{broken json");
    const api = createLogicApiWithRecordingBridge(bridge);

    const failure = await api.open("graph-1").catch((e: unknown) => e);

    expect(failure).toBeInstanceOf(LogicGraphInvalidJsonError);
    expect(failure).not.toBeInstanceOf(SyntaxError);
    expect((failure as Error).name).toBe("LogicGraphInvalidJsonError");
    expect((failure as Error).message).toContain("invalid JSON");
  });

  test("falsation: malformed list and getActive JSON reject typed, not SyntaxError", async () => {
    const bridge = createLogicBridge();
    const api = createLogicApiWithRecordingBridge(bridge);

    bridge.queueValue("list_logic_graph_assets", "not-json");
    const listFailure = await api.list().catch((e: unknown) => e);
    expect(listFailure).toBeInstanceOf(LogicGraphInvalidJsonError);
    expect(listFailure).not.toBeInstanceOf(SyntaxError);

    bridge.queueValue("get_logic_graph", "{oops");
    const activeFailure = await api.getActive().catch((e: unknown) => e);
    expect(activeFailure).toBeInstanceOf(LogicGraphInvalidJsonError);
    expect(activeFailure).not.toBeInstanceOf(SyntaxError);
  });

  test("real adapter getActive: 'No logic graph open' resolves null; empty resolves null", async () => {
    const bridge = createLogicBridge();
    const api = createLogicApiWithRecordingBridge(bridge);

    bridge.queueThrow("get_logic_graph", "No logic graph open");
    await expect(api.getActive()).resolves.toBeNull();

    bridge.queueValue("get_logic_graph", "");
    await expect(api.getActive()).resolves.toBeNull();
  });

  test("unclassified bridge throws propagate unchanged (not swallowed into null)", async () => {
    const bridge = createLogicBridge();
    const api = createLogicApiWithRecordingBridge(bridge);
    // Unprefixed serde string from a Rust body-load failure: documented
    // as unclassifiable at this seam, so it must surface verbatim.
    bridge.queueThrow("open_logic_graph_asset", "missing field `nodes`");
    await expect(api.open("graph-1")).rejects.toBe("missing field `nodes`");

    const missingBinding = new Error("get_logic_graph export not available");
    bridge.queueThrow("get_logic_graph", missingBinding);
    await expect(api.getActive()).rejects.toBe(missingBinding);
  });

  test("real adapter exposes pending bridge call before settle", async () => {
    const bridge = createLogicBridge();
    const deferred = bridge.queueDeferred("get_logic_graph");
    const api = createLogicApiWithRecordingBridge(bridge);

    const promise = api.getActive();
    await new Promise((r) => setTimeout(r, 0));
    expect(bridge.calls[0].state).toBe("pending");

    deferred.resolve(JSON.stringify(logicGraph()));
    const graph = await promise;
    expect(graph?.asset_id).toBe("graph-1");
    expect(bridge.calls[0].state).toBe("settled");
  });
});
