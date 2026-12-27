# TypeScript authoring SDK (TASK-174)

Typed builders plus a thin client over the existing Rust contracts.
No new persistence format, no new server, no DSL parser: the fluent
builders below are the authoring DSL, and persistence goes through
the TASK-172 `editor-scene-cli` binary (spawn transport) against a
real project directory.

## Source of truth for every type

`types.ts` is derived from the Rust contract — nothing is invented:

| TS type(s) | Rust source |
| --- | --- |
| `SceneDocument`, `SceneEntity`, `Vec2`, `RgbaColor`, `Anchor` | `crates/editor-model/src/document.rs` |
| `ComponentInstance` | `crates/editor-model/src/component.rs` |
| `SceneInstance`, `ComponentOverride`, `ComponentOverrideStatus` | `crates/editor-model/src/scene_instance.rs` |
| `SceneAssetDocument`, roles, relationships | `crates/editor-model/src/scene_asset.rs` |
| `CapabilityInventory`, `CapabilityEntry`, `CapabilityStatus` | `crates/editor-protocol/src/inventory.rs` + `capabilities.json` (TASK-171) |
| `CliSceneSummary`, `CliOpenResult`, error codes | output contract of `crates/editor-application/src/bin/editor-scene-cli.rs` (TASK-172) |

Serde encode rules are mirrored (optional `local_id`/`parent`,
empty collections omitted, unknown fields tolerated via index
signatures per ADR-0046 rule 2).

## Usage (Node.js)

```ts
import {
  EditorSdk, entity, placeInstance, scene, transform2D, vec2,
} from "./index.js";
import { createNodeCliTransport } from "./cli-transport.js";

const transport = createNodeCliTransport({
  cliPath: "/path/to/target/debug/editor-scene-cli",
});
const sdk = new EditorSdk({ projectDir: "/path/to/project", transport });

const created = await sdk.createScene({
  path: "scenes/main.scene.json", sceneId: "main", name: "Main",
});

const document = scene("main", "Main")
  .entity(entity("player", "Player").component(transform2D(vec2(100, 200))))
  .instance(placeInstance({
    instanceId: "hero_1", assetRef: "actors/hero", assetVersionSeen: 1,
  }))
  .build();

await sdk.saveScene({
  path: "scenes/main.scene.json",
  document,
  expectedRevision: created.revision, // optimistic-concurrency guard
});

const reopened = await sdk.openScene("scenes/main.scene.json");
await transport.dispose();
```

Errors are discriminated: `catch` an `SdkError` and branch on
`error.info.kind` (`not_found`, `already_exists`,
`revision_conflict` — carrying `expectedRevision`/`actualRevision` —
`invalid_input`, `store_error`, `usage`, `transport`, `unexpected`).
Builder validation failures reuse the same surface.

Browser code may import `index.js` (core) but never
`cli-transport.js` (Node-only spawn transport).

## Persistent transport & programmable runtime (TASK-194)

`persistent-transport.js` backs the same `EditorSdk` with one
long-lived `editor-sdk-server` process (newline-delimited JSON over
stdio) instead of a spawn per operation — same results and error
kinds, chosen at construction time:

```ts
import { createNodePersistentTransport } from "./persistent-transport.js";

const transport = createNodePersistentTransport({ serverPath, projectDir });
const sdk = new EditorSdk({ projectDir, transport });
// ...authoring exactly as above...
await transport.dispose(); // clean server shutdown, no orphans
```

Only the persistent transport carries runtime sessions
(`launchRuntime`/`stepRuntime`/`runRuntime`/`setRuntimeInput`/
`inspectRuntime`/`cancelRuntime`/`closeRuntime`/`exportScene`):
a stored scene runs headless on the shared gameplay runtime, a
long `runRuntime` stops between ticks on `cancelRuntime`, and
`exportScene` writes the generated Rust source with a verified
hash. The short transport rejects these with kind `transport`.
Proof programs: `persistent-roundtrip.ts` (end-to-end) and
`transport-benchmark.ts` (the same 100 operations through both
transports, results compared per operation).

## MCP transport & Code Mode (TASK-195)

`mcp-transport.ts` backs the same `EditorSdk` with the
catalog-derived MCP tools instead of the CLI spawn:

- `createNodeMcpTransport({ serverPath, projectDir })` — outside:
  one long-lived `editor-mcp-server` child (JSON-RPC `tools/call`
  over stdio), same results and error kinds.
- `createBridgeMcpTransport(call)` — inside OpenSandbox/Code
  Mode: wraps the shim-injected `globalThis.mcp.call`, crossing
  the host-enforced file bridge to the same MCP server.

One argv-to-tool translation serves both, so the identical
program source runs in both modes (transport construction is
the only difference). Proof: `mcp-codemode-roundtrip.ts` —
outside via the node transport it prints
`MEASURE mode=direct-mcp calls=12 payload_bytes=5360 ...`;
inside via `editor-code-mode --bundle-dir <compiled-sdk>` the
same program prints `mode=sandbox-bridge` with the same call
count and tool payload bytes, and the store result matches
(the service-generated logic `asset_id` aside). Tokens are
NOT_RUN (no LLM in the loop); bytes are a declared proxy.

Declared MCP limits: `openScene` has no MCP tool (full-document
reads stay off MCP; compose `getScene`/`listEntities`/
`getEntity`), kit operations are not in the capability catalog,
and runtime sessions stay on the persistent transport. The MCP
server can also start `--read-only`, refusing non-read tools
with `permission_denied`; every tool description declares its
passport effect and required permission either way.
`transport.mcpStats()` reports `{calls, payloadBytes}`.

## npm package

This directory is also the publishable npm package `@bevy2d/editor-sdk`
(version tracked with the release train; see `package.json`). The
editor app (`frontend/package.json`, `private: true`) is unaffected:
it does not import this package and its build/scripts are unchanged.

```bash
# from this directory (uses the frontend's TypeScript)
npm run build   # tsc -p tsconfig.build.json -> dist/*.js + *.d.ts
npm pack        # prepack rebuilds, then packs dist/ + README.md
```

Entry points: `.` (core — builders, `EditorSdk`, errors, types) plus
the Node-only transport subpaths `./cli-transport.js`,
`./persistent-transport.js` and `./mcp-transport.js`, and
`./installed.js` (TASK-528 installed-application discovery).

The native binaries are NOT bundled in the npm package (and no
postinstall step downloads them). The Node transports spawn
`editor-scene-cli`, `editor-sdk-server` and `editor-mcp-server`
from the GitHub Releases cartridge of bevy-2d-editor; pass their
paths explicitly via `cliPath` / `serverPath` — the transports
never search `PATH` or the repo checkout. The package tarball
includes `LICENSE-MIT` and `LICENSE-APACHE`. The package has not
been published to the npm registry yet (scope/token/publisher are
an operator decision; registry status NOT_RUN); until then,
install from a packed tarball (`npm pack` in this directory, built
with the frontend's locked TypeScript) or the release candidate
directory.

### SDK <-> native binary compatibility (enforced, TASK-527)

The SDK and the native binaries are one release: they must carry
the **exact same version** (this package's `version`, equal to the
candidate manifest's `version`). Install both halves of the same
pair:

```bash
tar -xzf bevy2d-editor-<version>-native-<target>.tar.gz   # candidate/release
npm install ./bevy2d-editor-sdk-<version>.tgz             # this package
```

```ts
const transport = createNodeCliTransport({
  cliPath: "<extracted-native-package>/bin/editor-scene-cli",
});
const sdk = new EditorSdk({ projectDir, transport });
await sdk.validateCompatibility(); // optional explicit check
```

Each Node transport verifies compatibility before its first
operation: the CLI and persistent transports probe
`<binary> --version` once (`editor-sdk-server` is probed before
the long-lived server is spawned); the MCP transport checks the
`initialize` handshake's `serverInfo.version` and negotiated
`protocolVersion`. A mismatch throws an `SdkError` with kind
`incompatible_version` (`expectedVersion`, `actualVersion`,
`binaryName`, `binaryPath`) naming both versions and the binary —
a cross-version install is diagnosed up front, never discovered
as an opaque protocol/JSON failure later. `play-scene` is not
spawned by any transport (runtime sessions run inside
`editor-sdk-server`); the bridge MCP transport has no local
binary or handshake to check and performs no gate (the host
runner owns pairing there). Pass `expectedVersion: null` to a
Node transport to disable the gate — mismatched development
builds only.

`scripts/test-sdk-packaged-consumer.sh` proves the packaged flow
end to end outside the checkout: packs the `.tgz`, installs it in
an isolated Node project, runs real CLI/persistent/MCP sessions
against the candidate binaries, and checks that a mismatched
binary is rejected by name on each transport.

### Connecting to the installed application (TASK-528)

When the editor is installed per-user (TASK-526,
`scripts/install-user.sh`), consumers need not hand-copy binary
paths at all: the `./installed.js` entrypoint resolves them from
the install receipt (`receipt.json`: version/owner/`paths.links`):

```ts
import { discoverInstalledEditor, installedMcpFragment }
  from "@bevy2d/editor-sdk/installed.js";
import { createNodeMcpTransport } from "@bevy2d/editor-sdk/mcp-transport.js";

const installed = await discoverInstalledEditor(); // XDG receipt, no PATH/repo search
const transport = createNodeMcpTransport({
  serverPath: installed.binaries["editor-mcp-server"],
  projectDir,
});
const fragment = installedMcpFragment(installed, { projectDir }); // read-only MCP host fragment
```

Discovery is narrow by design: explicit `receiptPath`/`appDir`,
else `$BEVY2D_APP_DIR`, else
`${XDG_DATA_HOME:-~/.local/share}/bevy2d-editor/receipt.json` — no
`PATH` scan, no checkout-relative guesses, no scanning other
projects. Failures are named before anything spawns: no usable
install throws kind `not_installed` (`reason`: `missing_receipt`,
`unparseable_receipt`, `wrong_product`, `missing_binary_link`,
`binary_not_executable`, `owner_mismatch`; message names the
expected receipt path); a receipt whose version is not this SDK's
throws the TASK-527 `incompatible_version` naming both versions.
Explicit `cliPath`/`serverPath` keep working unchanged. The shell
equivalent for MCP hosts is `bevy2d agent-config --project-dir <dir>`
(read-only unless `--write`; prints only, never writes host config);
`scripts/test-agent-installed.sh` proves the whole installed-agent
journey outside the checkout.

## Verify

```bash
bld rust cargo build -p editor-application --bin editor-scene-cli
frontend/node_modules/.bin/tsc -p frontend/src/sdk/tsconfig.json --noEmit
OUT=$(mktemp -d)
frontend/node_modules/.bin/tsc -p frontend/src/sdk/tsconfig.json \
  --noEmit false --outDir "$OUT" --rootDir frontend/src/sdk
printf '{"type":"module"}\n' > "$OUT/package.json"
EDITOR_SCENE_CLI="$PWD/target/debug/editor-scene-cli" node "$OUT/authoring-roundtrip.js"
```

`authoring-roundtrip.ts` prints one `PASS` line per assertion and a
final `ROUNDTRIP PASS`; it cleans up every temp directory it creates.

## Logic graphs & animation clips (TASK-193)

Logic Graph bodies persist under `logic_graphs/<logical>.logic.json`
(the GUI layout) and are mutated one semantic operation at a time
(`createLogicGraph`, `addLogicNode`, `connectLogicPorts`,
`setLogicNodeField`, …) through the model's own `LogicCommand`
apply — the same processor the GUI session uses. The DSL is
composition: `logicGraph().node(sensorNode(…)).connect(…).build()`
emits the specs those operations execute. Every mutation returns
the model's mechanical `inverse`; replaying inverses in reverse
via `applyLogicCommand` is the native undo (there is no history in
the stateless service — the GUI session keeps its own).

```ts
const spec = logicGraph()
  .node(sensorNode("key", "sensor.key_pressed", { key: "Space" }))
  .node(actuatorNode("jump", "actuator.apply_impulse", { direction: "up", force: 3 }))
  .connect("key", "pressed", "jump", "activate")
  .build();
await sdk.bindLogicToEntity({ path: scenePath, entityId: "hero", logicalPath: "logic/jump" });
```

Animation clips are scene-level data (`animation_clips`): author
them with `animationClip`/`regularGridClip` (mirroring the model's
`regular_grid` math and validation), add timed markers, and assign
with `assignAnimationClip` (writes Sprite2D `clip` +
`clip_auto_play`, requiring a defined clip; clearing removes both
keys). Removing a clip unbinds every entity/instance binding and
reports the linked ids plus each entity's previous auto-play
(TASK-419 shared semantics, mirroring the GUI). Mutations return
the replaced value as the undo payload. There is no
clip-transition data in the model: switching clips at runtime is
the `actuator.set_animation` node — a declared exception in the
capability inventory, not invented data.

`logic-animation-roundtrip.ts` exercises the whole flow plus the
discriminated errors and both undo paths, printing
`LOGIC ANIMATION ROUNDTRIP PASS`.

## Game operations (TASK-587)

`GameSdk` drives the same `editor-build-cli` dispatcher as the CLI:
`planGame`, `buildGame`, `playGame`, `stopGame`, `gameStatus`,
`cancelGame`, `exportGame`, `verifyGame`. Every operation binds the
explicit `projectDir` from the constructor and returns the stable
envelope `{ok, operation, phase, identity, error, next_action,
progress}` (wire snake_case, like the rest of the SDK);
`identity.revision` is the `game.plan` fingerprint and
`identity.build_id` the `BUILD-INFO.json` SHA-256, identical on both
surfaces for the same project at the same revision — a folder built
via the SDK verifies via the CLI and vice versa. Failures throw
`SdkError` with discriminated game kinds (`blocked_plan`,
`revision_conflict`, `operation_conflict`, `integrity_mismatch`,
`build_id_mismatch`, `pid_identity_mismatch`, …) carrying `phase`,
`nextAction` and `identity`. `playGame` plays a built folder as a
tracked session; `stopGame`/`cancelGame` only ever signal the pid
that session spawned (verified by `/proc` start time), so nothing
foreign is killed and nothing is left orphaned. This does not
replace `runtime.launch` (headless simulation) or `play-scene`
(regression).

```ts
import { GameSdk } from "@bevy2d/editor-sdk";
import { createNodeGameCliTransport } from "@bevy2d/editor-sdk/game-transport.js";

const game = new GameSdk({
  projectDir: "/path/to/project",
  transport: createNodeGameCliTransport({ cliPath: "/path/to/editor-build-cli" }),
});
await game.validateCompatibility();
const plan = await game.planGame({ template: "/path/to/play-window" });
const built = await game.buildGame({
  outDir: "/path/to/dist/game",
  template: "/path/to/play-window",
  expectedRevision: plan.identity.revision,
});
const played = await game.playGame({ buildDir: built.out_dir });
const status = await game.gameStatus(); // phase: "running"
await game.stopGame({ operationId: played.identity.operation_id });
const exported = await game.exportGame({ buildDir: built.out_dir, out: "/path/to/game.tar.gz" });
await game.verifyGame({ tar: exported.tar });
```

## Limits

- The CLI persists **scene documents**; a built `SceneAssetDocument`
  is authored/validated in-process and referenced from scenes via
  `placeInstance({ assetRef })`. Writing asset-document files into a
  project store remains the host application's job.
- One CLI process per operation (short-lived spawn, awaited to
  completion). No daemon, no server.
- Only `available` inventory operations are surfaced; protocol
  traits without adapters (most of `SceneApi`, `WorldApi`, … per
  TASK-171) are intentionally not wrapped until they gain one.
