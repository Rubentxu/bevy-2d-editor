# Agentic delivery: install, surfaces, and the end-to-end journey (TASK-185)

An external agent can work on a Bevy 2D Editor project with no GUI:
discover capabilities, create a game (Platformer kit), modify it in
one composed execution, simulate it headlessly with assertions,
diagnose failures from causal events, render it offscreen, and
export a compiled Rust scene. This document is the install +
entry-points guide; `docs/agentic-parity-matrix.md` is the generated
capability × surface matrix (regenerate, never edit by hand).

## Prerequisites

- Rust toolchain (cargo). The workspace builds offline against the
  local registry cache; on a cold machine drop `--offline` (or set
  `EDITOR_JOURNEY_ONLINE=1` for the journey script).
- `bld` (optional resource-capped wrapper used on the reference
  host): every command below is shown as `bld rust cargo ...`;
  plain `cargo ...` works identically without it.
- Node.js (SDK transport spawns the CLI through Node; Code Mode runs
  agent programs under Node).
- For the TypeScript kit demo only: a TypeScript compiler. Either
  `npm --prefix frontend ci` once (creates
  `frontend/node_modules/.bin/tsc`; needs network), or point `TSC`
  at any existing `tsc`.

## Build the agent binaries

From a clean checkout:

```sh
bld rust cargo build --offline -p editor-application --bins
# -> target/debug/editor-scene-cli
# -> target/debug/editor-mcp-server
# -> target/debug/editor-code-mode
```

The harness tests used by the journey compile on first use
(`examples-bevy-harness`, `#[ignore]`d so default runs stay cheap):

```sh
bld rust cargo test --offline -p examples-bevy-harness \
  --test platformer_scenario --test headless_runtime \
  --test causal_observability --test offscreen_render \
  --test export_minimal --no-run
```

## Surfaces

### CLI (`editor-scene-cli`, TASK-172)

```sh
target/debug/editor-scene-cli capabilities
target/debug/editor-scene-cli create --project-dir <dir> \
  --path scenes/main.scene.json --scene-id main --name Main
target/debug/editor-scene-cli get    --project-dir <dir> --path scenes/main.scene.json
target/debug/editor-scene-cli kit-install --project-dir <dir> --from <kit-dir-in-project>
target/debug/editor-scene-cli kit-list    --project-dir <dir>
```

Output contract: one JSON object on stdout (exit 0), or a structured
JSON error on stderr (exits 2/3/4/5/6). Saves accept
`--expected-revision` (SHA-256 of stored bytes) and refuse stale
writes without touching the stored scene.

### MCP server (`editor-mcp-server`, TASK-176/181)

Stdio MCP server rooted at one authorized project directory.
Tools: `discover`, `describe`, `inspect`, `scene.create`,
`scene.get`, `scene.save`, `scene.list`, `lens.list`, `lens.query`.
There is deliberately no tool returning a full scene document.

Client configuration (e.g. an MCP host) — **installed application
(TASK-526/528, preferred)**: generate the per-project fragment from
the install receipt instead of hand-copying paths that go stale when
the checkout/candidate moves:

```sh
bevy2d agent-config --project-dir /abs/path/to/project > fragment.json
# merge fragment.json into your MCP host's configuration yourself;
# the generator only prints to stdout — it never writes host config
```

The fragment pins the installed `editor-mcp-server` (receipt
`paths.links`, absolute) and stays read-only (`--read-only` refuses
every non-read tool with `permission_denied`): pass `--write` only
for a project the agent is authorized to modify. `bevy2d doctor`
additionally reports `agent-binary-version` (MCP/CLI binaries vs the
receipt version) so an incompatible install is named up front.

Development alternative (checkout build, hand-written paths):

```json
{
  "mcpServers": {
    "bevy-editor": {
      "command": "/abs/path/to/target/debug/editor-mcp-server",
      "args": ["--project-dir", "/abs/path/to/project", "--read-only"]
    }
  }
}
```

### Code Mode (`editor-code-mode`, TASK-177; TASK-189 OpenSandbox)

Runs one agent JavaScript program against the MCP tools in a single
execution **inside an OpenSandbox sandbox** (allowlist, path
confinement, call/output/timeout budgets, resource limits,
deny-all egress; host/provider credentials stay host-side). The
program never runs on the host: without a configured, reachable
provider the run is rejected (`provider_unavailable`, exit 9).
Local loopback deployment (no downloads): `docs/code-mode-opensandbox.md`.
Program (`program.mjs`):

```js
const created = await mcp.sceneCreate({
  path: "scenes/main.scene.json", scene_id: "main", name: "Main",
});
const doc = {
  version: "0.1", scene_id: "main", name: "Main",
  entities: [{
    id: "ent_hero", local_id: "ent_hero", name: "Hero", parent: null,
    components: [{ type_id: "editor.Transform2D",
                   values: { translation: { x: 1.0, y: 2.0 } } }],
    extension_data: {},
  }],
  instances: {}, extension_data: {},
};
const saved = await mcp.sceneSave({
  path: "scenes/main.scene.json", document: doc,
  expected_revision: created.revision,
});
await mcp.inspect({ path: "scenes/main.scene.json", limit: 5 });
```

```sh
EDITOR_CODEMODE_OPENSANDBOX_URL=http://127.0.0.1:18089 \
EDITOR_CODEMODE_OPENSANDBOX_API_KEY=<local key> \
target/debug/editor-code-mode --project-dir <dir> --program program.mjs
# stdout: exactly one JSON envelope; outcome=completed on success
```

Installed application (TASK-528): spawn the installed
`editor-code-mode` bin link instead (receipt `paths.links`) — the
fail-closed gate is unchanged: without an explicitly configured,
reachable OpenSandbox provider the run is rejected
(`provider_unavailable`, exit 9, nothing executes), and the fragment
above never fabricates a provider. GUI WebMCP likewise only registers
tools when the page's own origin exposes `modelContext` over the open
graphic session; it does not reach another origin's OPFS or the
native stdio MCP server.

Note: each `sceneSave` changes the revision; chain
`expected_revision` from the previous save's return value.

### TypeScript SDK + Platformer kit (TASK-174/182)

`frontend/src/sdk/` (`EditorSdk`, builders, Node CLI transport).
Runnable proofs (also used by the journey):

```sh
bld rust cargo build --offline -p editor-application --bin editor-scene-cli
OUT=$(mktemp -d)
frontend/node_modules/.bin/tsc -p kits/platformer/tsconfig.json \
  --noEmit false --outDir "$OUT" --rootDir .
printf '{"type":"module"}\n' > "$OUT/package.json"
EDITOR_SCENE_CLI=$PWD/target/debug/editor-scene-cli node "$OUT/kits/platformer/demo.js"
# -> 16 PASS asserts, KIT-DEMO PASS
```

### WebMCP (TASK-180)

Browser-side adapter registering 7 tools (`discover`, `describe`,
`inspect`, `scene.get`, `scene.rename_entity`,
`scene.set_component_field`, `scene.undo`) over the open graphic
session when `navigator.modelContext.registerTool` exists; without
support the GUI is untouched and the SDK is the fallback. A real
WebMCP-capable browser is **NOT_RUN** in the reference environment
(no `modelContext`); evidence is the headless adapter test (TASK-180).

## The end-to-end journey (TASK-185)

`scripts/agent-journey.sh` executes the full agent workflow against
real artifacts and asserts state at every step (output content,
stored bytes, test outcomes — never mere execution). From a clean
checkout:

```sh
# clean tree (example with git archive; any fresh clone works)
CLEAN=$(mktemp -d) && git archive HEAD | tar -x -C "$CLEAN"

EDITOR_JOURNEY_ROOT="$CLEAN" \
CARGO_TARGET_DIR="$PWD/target" \
TSC="$PWD/frontend/node_modules/.bin/tsc" \
bash scripts/agent-journey.sh
```

`CARGO_TARGET_DIR` pointing at an existing target dir is the
declared fast path (sources still come from `EDITOR_JOURNEY_ROOT`);
omit it and the journey builds into `$CLEAN/target`. Without `TSC`,
the script uses `$EDITOR_JOURNEY_ROOT/frontend/node_modules/.bin/tsc`
or a `tsc` on PATH, and declares the kit step NOT_RUN if none exists.
Each step prints `STEP <name> PASS|FAIL|NOT_RUN <detail>`; exit code
is 0 only when nothing FAILs. The GUI smoke step runs only when
Playwright + browser + built WASM already exist in the tree (single
spec, `--workers=1`); otherwise it declares NOT_RUN with the exact
missing prerequisite.

Parity matrix:

```sh
python3 scripts/generate-parity-matrix.py   # rewrites docs/agentic-parity-matrix.md
```

## Evidence (executed 2026-12-23 at base commit 0e06d6a)

Clean-checkout journey (sources: `git archive HEAD` → mktemp;
artifacts: shared `target/` via `CARGO_TARGET_DIR`, declared;
`bld` for every Rust build; focal `-p` tests only):

| Step | Command (core) | Result |
| --- | --- | --- |
| build | `bld rust cargo build --offline -p editor-application --bins` | PASS |
| discover-cli | `editor-scene-cli capabilities` | PASS (75 entries: 33 available, 18 ui-only, 24 not-implemented) |
| discover-mcp | `scripts/agent-journey-mcp.py` (real stdio server) | PASS (9 tools, discover total=75, describe, lens.list) |
| create-kit | tsc + node `kits/platformer/demo.js` | PASS (16 asserts, KIT-DEMO PASS) |
| modify-codemode | `editor-code-mode --program program.mjs` | PASS (5 MCP calls, rename verified in stored bytes) |
| simulate | `bld rust cargo test -p examples-bevy-harness --test platformer_scenario --test headless_runtime -- --ignored` | PASS (2+4 tests) |
| diagnose | `... --test causal_observability -- --ignored` | PASS (5 tests) |
| render | `... --test offscreen_render -- --ignored --nocapture` | PASS (real PNGs on Vulkan; motion diff 0.1120, replay diff 0) |
| export | `... --test export_minimal -- --ignored` | PASS (generated scene.rs compiles and runs in harness) |
| gui-smoke (in journey) | gate on clean tree | NOT_RUN (no `frontend/node_modules` in clean checkout; declared, cost named in script) |
| gui-smoke (main tree) | `npx playwright test capabilities-smoke --workers=1` | PASS (21 passed, 3.0m) after `npx playwright install chromium` supplied the missing headless-shell v1234; ports 5173/11436 freed afterwards |

Summary line of the clean run: `SUMMARY pass=9 fail=0 not_run=1`,
exit 0. The sibling export path `export_character` exists
(`--test export_character -- --ignored`) and was not part of this run.

## Limits and declared gaps

- The parity matrix declares every gap: 24 inventory
  `not-implemented` protocol ops have no adapter on any surface
  (GUI-only exceptions for `SceneApi.*` editing via the dispatcher
  flow are marked `ui-only`); agent surfaces deliberately lack a
  full-document read (`scene.open`); lenses are MCP-only and absent
  from the Code Mode default allowlist and WebMCP.
- Code Mode network isolation is NOT_RUN by design (TASK-177) —
  same-uid child, no network namespace; do not claim isolation.
- Offscreen rendering needs a usable wgpu backend; without one the
  journey step is NOT_RUN (TASK-179 failure mode), never a fake PNG.
- WebMCP in a real capable browser: NOT_RUN (TASK-180 evidence is a
  simulated client over a faithful in-memory bridge).
- The GUI smoke is one spec (~3 min at `--workers=1`); the full
  Playwright suite was not run (operator resource policy).
- Independent review is the supervisor's step: re-run the journey
  command above and `python3 scripts/generate-parity-matrix.py`
  (deterministic output) against this commit.
