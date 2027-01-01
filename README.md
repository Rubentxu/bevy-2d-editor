# Bevy 2D Editor

_CI is local PipelineK (`pipelines/ci/*.pipeline.kts`, TASK-121/TASK-188): `cargo fmt`, focal tests, `cargo check wasm32`, frontend lint/format/typecheck, three-budget bundle check (ADR-0029), and docs-check. There is no `.github/workflows/ci.yml`._
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Version](https://img.shields.io/github/v/tag/Rubentxu/bevy-2d-editor?label=version)](https://github.com/Rubentxu/bevy-2d-editor/releases)

Bevy 2D Editor offers a native Bevy editing mode and a browser workspace. Native Studio edits existing projects on disk. The browser workspace supports broader authoring workflows including reusable Scene Assets, component schemas, layers and Logic Bricks. Its React and TypeScript interface uses a Rust core compiled to WebAssembly and stores project data in OPFS.

## Native Studio for Linux

Extract the entire Studio archive to a writable directory and open **Bevy-2D-Studio**. It finds `project/project.json` next to the executable and opens the active scene. The native editor is an optional plugin in the game engine. Editing, Play and the exported game use the same Bevy application, scene loader, native sprite projection and camera code. The plugin pauses simulation while editing. Starting Play or returning to Edit rebuilds the scene from the current authored document, including unsaved edits. Simulation changes are discarded on Stop.

| Task | Control |
| --- | --- |
| Open an existing project or scene | Drop its folder, `project.json` or `.scene.json` onto the window in Edit |
| Switch scene | Page Up / Page Down |
| Select | Click a sprite or press Tab to cycle through entities |
| Move | Arrow keys for one unit, Shift + arrows for ten |
| Undo a move | Ctrl+Z |
| Save the current scene | Ctrl+S |
| Reload a saved scene | F6 |
| Play or stop | F5 |
| Move, jump, pause and restart during Play | A/D or arrows, Space, P and R |
| Build a Linux game | Save, then press F9. Open the new `build-*` directory beside the project |
| Exit | Esc. Unsaved changes require confirmation |

After a full second in the same mode, the window title shows Bevy application frames per second measured against the real clock. This measures engine updates, independently of physics ticks and virtual pause. The display driver can present fewer frames.

The native route operates on **unpacked** project files. Extract a browser backup first. It currently covers scene selection, placement, testing and Linux builds. Use the browser workspace for advanced authoring such as logic graphs and rig construction. Native Studio requires a supported graphics driver and Bevy's runtime libraries. It runs locally without a browser, Node, a server or a Rust toolchain on the end user's machine.

Developers can build from the repository root and optionally package an existing project. Use a fresh output directory outside the project. The packaging script transfers every authoring source (scenes, scene assets, logic graphs, worlds, schemas, resources and win scripts), refuses incomplete copies (missing mandatory dependency or symlink) with no partial delivery, and writes copy receipts outside `project/`. It needs the dry-run plan CLI built once:

```sh
cargo build --release -p editor-bevy --bin play-window
cargo build -p editor-application --bin editor-game-plan-cli
target/release/play-window --editor --project /path/to/project
scripts/package-native-studio.sh target/release/play-window /path/to/project /tmp/Studio
scripts/test-package-native-studio.sh  # TASK-827 transfer checks
```

## Quickstart

```sh
git clone https://github.com/Rubentxu/bevy-2d-editor.git
cd bevy-2d-editor
just setup
just dev
```

Open <http://localhost:5173> in Chromium or Chrome.

## Download (no build)

Prebuilt assets for `v0.110.13` are on [GitHub Releases](https://github.com/Rubentxu/bevy-2d-editor/releases/tag/v0.110.13): both tarballs plus `SHA256SUMS` and `CANDIDATE-MANIFEST.json` (the candidate identity: version, commit, per-artifact and per-binary digests).

### One journey, no privileges (recommended)

No compiler, no `sudo`, no system paths. From a checkout (or a directory holding the downloaded candidate files), install into your user profile with one command:

```sh
scripts/install-user.sh <candidate-dir>   # e.g. a downloaded release dir, or dist/candidates/<candidate-id>
bevy2d open                               # Studio at http://127.0.0.1:8000, browser opens
bevy2d version --json                     # what is installed (from the install receipt)
bevy2d doctor                             # install diagnosis (receipt, digests, links)
bevy2d update <candidate-or-release-dir>  # explicit update to a local candidate/promoted dir (never silent)
bevy2d rollback                           # back to the retained previous version
bevy2d uninstall                          # removes only this install's own files
```

The installer verifies `SHA256SUMS` and the manifest hashes first (a tampered candidate installs nothing), then lays down a versioned payload, links the eight tools plus `bevy2d` into your bin dir, and writes a receipt copied from `CANDIDATE-MANIFEST.json` — never a hand-written version string. Re-running it over the same candidate is idempotent; installing a different candidate is an explicit update: the previous payload is retained (`bevy2d rollback` returns to it, bytes intact), the new payload must pass the doctor integrity gate or the update rolls back automatically, and nothing is fetched from the network or changed in the background. Your project lives in the browser (OPFS) and updates never touch it. It starts no proxy and no MCP server, and it never edits your shell startup files: if `~/.local/bin` is not on your `PATH` it prints the one `export` line to add yourself. Installing needs only `tar`, `sha256sum` and `python3`; `bevy2d open` additionally needs `node` to serve the bundle. Paths (all overridable for tests with `--data-home` / `--bin-dir`):

| What | Where (defaults) |
| --- | --- |
| Payload + receipt | `${XDG_DATA_HOME:-~/.local/share}/bevy2d-editor/` (`versions/<candidate-id>/`, `current`, `receipt.json`) |
| Commands | `${XDG_BIN_HOME:-~/.local/bin}/` — symlinks: the eight tools + `bevy2d` |
| Menu entry | `${XDG_DATA_HOME:-~/.local/share}/applications/bevy2d-editor.desktop` (`--no-desktop` skips it) |

`bevy2d open` binds loopback only, at a stable origin (`http://127.0.0.1:8000/`); if that port is busy it says so and exits without silently moving to another origin — re-run with `--port <free-port>`. Recovery: `bevy2d doctor` names the failing check; re-running the installer over the same candidate refreshes a damaged install. The optional AI proxy (`ai-proxy`) reads your `OPENAI_API_KEY` from the environment only — the key is never written into the bundle, the receipt, or any generated config. Supported platform: Linux x86_64 on Ubuntu 24.04 or newer (glibc ≥ 2.39, TASK-521).

### Manual tar journey (unchanged)

If you prefer to place the files yourself, the original flow still works. Download and verify (run from the download directory):

```sh
curl -fLO https://github.com/Rubentxu/bevy-2d-editor/releases/download/v0.110.13/bevy2d-editor-0.110.13-native-x86_64-unknown-linux-gnu.tar.gz
curl -fLO https://github.com/Rubentxu/bevy-2d-editor/releases/download/v0.110.13/bevy2d-editor-0.110.13-web.tar.gz
curl -fLO https://github.com/Rubentxu/bevy-2d-editor/releases/download/v0.110.13/SHA256SUMS
sha256sum -c SHA256SUMS
```

Native tools — all eight binaries ship together under `bin/` (`ai-proxy`, `editor-code-mode`, `editor-doctor-cli`, `editor-mcp-server`, `editor-playtest-cli`, `editor-scene-cli`, `editor-sdk-server`, `play-scene`):

```sh
tar -xzf bevy2d-editor-0.110.13-native-x86_64-unknown-linux-gnu.tar.gz
export PATH="$PWD/bevy2d-editor-0.110.13-native-x86_64-unknown-linux-gnu/bin:$PATH"
editor-scene-cli --help
```

Web editor — static bundle, served locally:

```sh
tar -xzf bevy2d-editor-0.110.13-web.tar.gz
cd bevy2d-editor-0.110.13-web
python3 -m http.server 8000
```

Open <http://localhost:8000> in Chromium or Chrome.

Tested platform: `x86_64-unknown-linux-gnu` (Ubuntu 24.04 baseline, glibc 2.39). The browser bundle is separate from the native Studio package described above, and `editor-code-mode` is fail-closed: it needs a reachable OpenSandbox provider and executes nothing on the host without one.

## Features

| Milestone                      | Production capability                                                                                                                                                                        |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Hito 0                         | Scene document, hierarchy, inspector, schemas, undo/redo, preview, and persistence                                                                                                           |
| Hito 1                         | AI-assisted editing, Rust/BSN export, multi-scene projects, and Scene Asset foundations                                                                                                      |
| Hito 2                         | Asset browser, Scene Asset authoring and placement, overrides, validation, layers, tiles, and auto-layers                                                                                    |
| Hito 3                         | `.bsn` import/export workflows and level inspector UX                                                                                                                                        |
| Hito 4                         | CodeMirror Rust editor, source integration, asset pipeline, play mode, and data hot reload                                                                                                   |
| Hito 5                         | Code-aware AI context across Rust source and editor assets (multi-source `MultiSourceContext` with token budget)                                                                             |
| Hito 6 (v0.80–v0.83)           | Defold-inspired 3-region dock layout, global search, workspace presets, drag-and-dock region swap (ADR-0024), floating panels + multi-select (ADR-0025), asset browser thumbnails (ADR-0026) |
| Hito 7                         | Scene Component authoring UX, catalog picker, validation, and placement helpers                                                                                                              |
| v0.85 + v0.86 (workflow-first) | editor-shell-integrity, workflow-surface-convergence, ModeContextBar, Hierarchy v2, Validation Center v2, Logic Workflow v2, Runtime Preview Inspector v2, AI Panel v2                       |
| v0.86.1 (release-health gate)  | rustfmt + Prettier + typecheck CI, three-budget bundle contract (ADR-0029), unified editor readiness signal, documentation drift detector                                                    |
| Logic Bricks                   | Sensor → Controller → Actuator graphs backed by compiled Rust evaluators                                                                                                                     |

See [docs/ROADMAP.md](docs/ROADMAP.md) for the detailed version history and status.

## Architecture

```text
+---------------- React / TypeScript ----------------+
| panels, hooks, CodeMirror, React Flow, Playwright   |
+-------------------------+---------------------------+
                          | wasm-bindgen
+-------------------------v---------------------------+
| Rust editor-bevy / WASM                             |
| scene model | commands | schemas | BSN | preview    |
| scene assets | instances | layers | Logic Bricks    |
+-------------+--------------------------+-------------+
              |                          |
       browser OPFS                Bevy preview
   project.json + assets          single canvas/app
              |
       optional Rust axum AI proxy -> Ollama/OpenAI
```

## Development commands

Run `just` to list all available recipes.

| Command             | Purpose                                                                               |
| ------------------- | ------------------------------------------------------------------------------------- |
| `just setup`        | Install `cargo-watch`, `wasm-pack`, frontend dependencies, and build development WASM |
| `just dev`          | Start the Vite development server                                                     |
| `just watch`        | Rebuild WASM when Rust source changes                                                 |
| `just wasm`         | Build development WASM                                                                |
| `just wasm-release` | Build optimized release WASM                                                          |
| `just build`        | Build the production frontend                                                         |
| `just check`        | Check the Rust WASM target                                                            |
| `just clean`        | Remove Rust, WASM, and frontend build output                                          |
| `just ai-proxy`     | Start the optional AI proxy                                                           |

## Testing and quality

Native builds link `bevy_audio`/cpal → `alsa-sys`, which needs an `alsa.pc` resolvable by pkg-config. With `alsa-lib-devel` (Fedora) or `libasound2-dev` (Debian/Ubuntu) installed there is nothing to do. Without them, run once per checkout:

```sh
tools/alsa-shim.sh
```

This generates a minimal shim under `target/alsa-shim/` from the system `libasound.so.2` (no machine-specific paths, nothing committed), and `.cargo/config.toml` already points `PKG_CONFIG_PATH` there, so later builds work in any shell with no manual variables. `eval "$(tools/alsa-shim.sh)"` additionally exports `PKG_CONFIG_PATH` for other pkg-config consumers.

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace --all-targets --release --locked
cd frontend && npm run lint
cd frontend && npm run format:check
cd frontend && npm run build:check
just test
```

Install Chromium once with `just test-install`. Run one Playwright file with `just test-one tests/smoke.spec.ts`, or use `just test-headed` for a visible browser.

## Documentation

- [User Guide](USER_GUIDE.md)
- [Contributing](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)
- [Changelog](CHANGELOG.md)
- [Architecture decisions](docs/adr/README.md)

## Contributing

Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a branch or pull request.

## License

The Rust editor core declares `MIT OR Apache-2.0`. You may use this project under either license at your option.
