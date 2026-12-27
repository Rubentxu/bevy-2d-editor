// TASK-588 composed Code Mode game program.
//
// One sandboxed execution composes plan -> build -> export ->
// verify over the injected `mcp` SDK (TASK-587 typed envelope via
// the MCP tools): the plan fingerprint guards the build, the
// immutable build_id binds build/export/verify, and only the
// summary references are printed — no build bytes ever cross the
// bridge into this context. Any mismatch throws and the host
// reports `program_error`.

const planned = await mcp.gamePlan({ template: "tpl/player" });
if (!planned.ok || planned.phase !== "planned") {
  throw new Error(`plan not planned: ${planned.phase}`);
}
const fingerprint = planned.identity.revision;

const built = await mcp.gameBuild({
  out_dir: "game-build",
  template: "tpl/player",
  expected_revision: fingerprint,
  ops_dir: "ops",
});
if (!built.ok || built.phase !== "built") {
  throw new Error(`build not built: ${built.phase}`);
}
const buildId = built.identity.build_id;
if (built.identity.revision !== fingerprint) {
  throw new Error("build revision does not match the plan fingerprint");
}

const exported = await mcp.gameExport({
  build_dir: "game-build",
  out: "game.tar.gz",
  id: buildId,
});
if (!exported.ok || exported.identity.build_id !== buildId) {
  throw new Error("export build_id does not match the build");
}

const verified = await mcp.gameVerify({ tar: "game.tar.gz" });
if (
  !verified.ok ||
  verified.status !== "verified_on_this_host" ||
  verified.identity.build_id !== buildId
) {
  throw new Error("verify does not bind the same build_id");
}

console.log(`GAME_COMPOSED build_id=${buildId} fingerprint=${fingerprint}`);
