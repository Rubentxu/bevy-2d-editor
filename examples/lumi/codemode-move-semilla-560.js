// TASK-560 [LUMI-06] — Code Mode program: move semilla_3 in ONE
// composed sandbox execution (no agent round-trip between calls).
//
// Edit (the SAME edit the SDK/MCP routes in compare-560.mjs apply):
//   semilla_3 editor.Transform2D.translation.x  120 -> 160
// guarded by expected_revision, plus a stale-revision probe that
// must be refused without overwriting. Reads back the entity.
//
// Run (real provider required; fail-closed without it):
//   EDITOR_CODEMODE_OPENSANDBOX_URL=http://127.0.0.1:<port> \
//   EDITOR_CODEMODE_OPENSANDBOX_API_KEY=<key | env only> \
//   editor-code-mode --project-dir <copy> \
//     --program examples/lumi/codemode-move-semilla-560.js \
//     --allow-tool discover --allow-tool scene.get \
//     --allow-tool entity.get --allow-tool component.set_field
//
// The injected shim exposes only a few typed helpers; every other
// tool goes through mcp.call(tool, args) with snake_case args.

const PATH = "scenes/el-despertar.scene.json";
const ENTITY_ID = "semilla_3";
const TYPE_ID = "editor.Transform2D";
const FIELD_PATH = "translation.x";
const FROM_X = 120;
const TO_X = 160;

const log = (name, data) =>
  console.log(`TASK560CM[${name}] ` + JSON.stringify(data));
function check(cond, label) {
  if (!cond) throw new Error(`ASSERT FAILED: ${label}`);
  log("PASS", { label });
}
const transX = (entity) =>
  entity.components.find((c) => c.type_id === TYPE_ID)?.values?.translation?.x;

// Discovery inside the sandbox: find the set-field passport
// (effect + required permission) without fixing any global count.
const discovered = await mcp.discover({
  query: "component.set_field", limit: 100,
});
const passport = (discovered.items ?? []).find(
  (i) => i.operation === "component.set_field",
) ?? null;
log("discover.component.set_field", {
  found: passport !== undefined,
  effect: passport?.effect ?? null,
  required_permission: passport?.required_permission ?? null,
  mcp_tool: passport?.mcp_tool ?? null,
});
check(passport !== undefined, "component.set_field passport discovered in sandbox");

const meta = await mcp.sceneGet(PATH);
check(typeof meta.revision === "string" && meta.revision.length > 0, "scene.get revision");
const rev0 = meta.revision;

// Negative-value probe (semilla_1 x=-120, then revert): JSON-arg
// routes accept negative scalars that argv routes reject (H5).
let negativeProbe = { attempted: true };
try {
  const neg = await mcp.call("component.set_field", {
    path: PATH, entity_id: "semilla_1", type_id: TYPE_ID,
    field_path: FIELD_PATH, value: -120, expected_revision: rev0,
  });
  const back = await mcp.call("component.set_field", {
    path: PATH, entity_id: "semilla_1", type_id: TYPE_ID,
    field_path: FIELD_PATH, value: -160, expected_revision: neg.revision,
  });
  negativeProbe = { ok: true, revertedRevision: back.revision ?? null };
} catch (e) {
  negativeProbe = { ok: false, code: e.code ?? null, message: String(e.message ?? e) };
}
log("negative_probe", negativeProbe);

const before = await mcp.call("entity.get", { path: PATH, id: ENTITY_ID });
check(transX(before.entity ?? before) === FROM_X, `before x=${FROM_X}`);

const edited = await mcp.call("component.set_field", {
  path: PATH,
  entity_id: ENTITY_ID,
  type_id: TYPE_ID,
  field_path: FIELD_PATH,
  value: TO_X,
  expected_revision: rev0,
});
log("component.set_field", { ok: edited?.ok ?? null, revision: edited?.revision ?? null });
check(edited?.ok === true, "component.set_field ok");
check(edited.revision !== rev0, "revision changed after edit");

// Stale-revision probe: the pre-edit revision must now be refused
// and must not overwrite the edit.
let stale = { refused: false };
try {
  const bad = await mcp.call("component.set_field", {
    path: PATH,
    entity_id: ENTITY_ID,
    type_id: TYPE_ID,
    field_path: FIELD_PATH,
    value: 999,
    expected_revision: rev0,
  });
  stale = { refused: false, unexpected: bad };
} catch (e) {
  stale = { refused: true, code: e.code ?? null, message: String(e.message ?? e) };
}
log("stale_revision_probe", stale);
check(stale.refused === true, "stale revision refused");

const after = await mcp.call("entity.get", { path: PATH, id: ENTITY_ID });
check(transX(after.entity ?? after) === TO_X, `after x=${TO_X} (stale probe did not overwrite)`);

console.log("TASK560CM PASS");
