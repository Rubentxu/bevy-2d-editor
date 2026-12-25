// TASK-245: build one small playable scene from empty INSIDE an
// OpenSandbox sandbox (editor-code-mode file bridge, TASK-189/195).
// The program only composes public MCP tools (scene.create /
// scene.save / inspect / scene.get) against the injected `mcp`
// SDK — same shape as the TASK-205 program this Lab succeeds.
// Run (server per docs/code-mode-opensandbox.md on a free loopback
// port; own server only, never a pre-existing one):
//
//   EDITOR_CODEMODE_OPENSANDBOX_API_KEY=<key> \
//   editor-code-mode --project-dir <empty-dir> \
//     --program examples/composition-lab/opensandbox_program.js \
//     --opensandbox-url http://127.0.0.1:<port>
//
// The saved scene is then playable on the host product runtime:
//   play-scene --scene <empty-dir>/scenes/sandbox-lab.scene.json \
//              --inputs "R,R,R,R,R"   # RESULT outcome=win score=1/1
//
// NOT_RUN in the TASK-245 session (declared, see DEFECTS.md CL8):
// no OpenSandbox server was started; the outputs above are the
// procedure's expected results (TASK-205 observed the identical
// program shape), NOT observations of this session. Without a
// configured provider the runner fails closed (`provider_unavailable`,
// exit 9) — there is no host fallback, by design.

const path = "scenes/sandbox-lab.scene.json";
const created = await mcp.sceneCreate({
  path,
  scene_id: "sandbox-lab",
  name: "Sandbox Lab (OpenSandbox-authored)",
});

function sprite(color, anchor = "Center") {
  return { color, anchor };
}

function base(name, x, y, sx, sy, color, anchor) {
  return [
    { type_id: "editor.Name", values: { name } },
    {
      type_id: "editor.Transform2D",
      values: {
        translation: { x, y },
        rotation: 0,
        scale: { x: sx, y: sy },
      },
    },
    { type_id: "editor.Sprite2D", values: sprite(color, anchor) },
    { type_id: "editor.Visible", values: { visible: true } },
  ];
}

const document = {
  version: "0.1",
  scene_id: "sandbox-lab",
  name: "Sandbox Lab (OpenSandbox-authored)",
  entities: [
    {
      id: "player",
      name: "Player",
      components: [
        ...base("Player", 0, 0, 1, 1, { r: 0.25, g: 0.85, b: 0.35, a: 1 }),
        {
          type_id: "game.PlayerController",
          values: { speed: 200, jump_force: 400 },
        },
      ],
    },
    {
      id: "ground",
      name: "Ground",
      components: base(
        "Ground",
        0,
        -40,
        800,
        40,
        { r: 0.3, g: 0.6, b: 0.3, a: 1 },
        "BottomCenter",
      ),
    },
    {
      id: "pickup_1",
      name: "Pickup",
      components: base("Pickup", 60, 0, 1, 1, { r: 0.95, g: 0.8, b: 0.2, a: 1 }),
    },
    {
      id: "goal",
      name: "Goal",
      components: base("Goal", 120, 0, 1, 1, { r: 0.4, g: 0.95, b: 0.95, a: 1 }),
    },
  ],
};

const saved = await mcp.sceneSave({
  path,
  document,
  expected_revision: created.revision,
});

const inspected = await mcp.inspect({ path, limit: 100 });
const names = inspected.entities.map((entity) => entity.name).sort();
if (inspected.entity_count !== 4 || names.join(",") !== "Goal,Ground,Pickup,Player") {
  throw new Error(
    `validation failed: entity_count=${inspected.entity_count} names=${names.join(",")}`,
  );
}

const got = await mcp.sceneGet(path);
if (got.revision !== saved.revision) {
  throw new Error("scene.get revision does not match the saved revision");
}

console.log(`OPENSANDBOX_SCENE_SAVED entities=${inspected.entity_count}`);
