// TASK-177 composed Code Mode example program.
//
// One execution, six MCP operations composed against the injected
// `mcp` SDK (no agent round-trip between them): discover the
// scene.save capability, describe scene.create, create the scene,
// save a document with two entities under the create revision,
// then validate the stored scene through inspect/scene.get before
// reporting success. Any mismatch throws and the host reports
// `program_error`; a wrong entity count can never pass silently.

const discovered = await mcp.discover({ api: "editor-mcp", limit: 100 });
if (!discovered.items.some((item) => item.id === "editor-mcp.scene.save")) {
  throw new Error("editor-mcp.scene.save not discoverable");
}

const described = await mcp.describe("editor-mcp.scene.create");
if (described.mcp_tool !== "scene.create") {
  throw new Error(`unexpected mcp_tool for scene.create: ${described.mcp_tool}`);
}

const path = "scenes/composed.scene.json";
const created = await mcp.sceneCreate({
  path,
  scene_id: "scene-composed",
  name: "Composed",
});

const document = {
  version: "0.1",
  scene_id: "scene-composed",
  name: "Composed",
  entities: [
    {
      id: "ent_player",
      name: "Player",
      components: [
        {
          type_id: "editor.Transform2D",
          values: { translation: { x: 10, y: 20 } },
        },
      ],
    },
    {
      id: "ent_coin",
      name: "Coin",
      components: [
        {
          type_id: "editor.Transform2D",
          values: { translation: { x: 30, y: 5 } },
        },
      ],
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
if (inspected.entity_count !== 2 || names.join(",") !== "Coin,Player") {
  throw new Error(
    `validation failed: entity_count=${inspected.entity_count} names=${names.join(",")}`,
  );
}

const got = await mcp.sceneGet(path);
if (got.revision !== saved.revision) {
  throw new Error("scene.get revision does not match the saved revision");
}

console.log(`COMPOSED_VALIDATED entities=${inspected.entity_count}`);
