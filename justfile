# Bevy 2D Editor — Development Commands

editor_crate := "crates/editor-wasm"
frontend     := "frontend"
wasm_out     := "frontend/src/wasm"
binaryen     := "133"
lumi_scene   := "examples/lumi/campana/scenes"
lumi_script  := "examples/lumi/campana/scripts"

# Show available commands
default:
    @just --list

# Install dev tools (cargo-watch for auto-rebuild)
install-tools:
    cargo install cargo-watch wasm-pack
    cd {{frontend}} && npm install
    @echo "Dev tools installed."

# Build WASM module — dev mode (fast, no wasm-opt)
wasm:
    cd {{editor_crate}} && ASDF_BINARYEN_VERSION={{binaryen}} wasm-pack build --target web --dev --out-dir ../../{{wasm_out}}
    @echo "WASM built to {{wasm_out}}"

# Build WASM in release mode via the canonical packaging oracle (TASK-716):
# cargo --release + stamp-checked wasm-pack (wasm-opt -Oz from binaryen
# {{binaryen}} toolchain metadata); a fresh package is skipped, never packed twice.
wasm-release:
    node tools/wasm-build/wasm-build.mjs ensure
    @echo "WASM (release) built to {{wasm_out}}"

# Install frontend dependencies
install:
    cd {{frontend}} && npm install

# First-time setup: tools + WASM + deps
setup: install-tools wasm
    @echo "Setup complete. Run 'just dev' to start."

# Dev mode: Vite + auto-rebuild WASM on Rust save (single command!)
dev:
    cd {{frontend}} && npm run dev

# Watch mode: auto-rebuild WASM on every Rust change (run in separate terminal)
watch:
    cd {{editor_crate}} && cargo watch -s "ASDF_BINARYEN_VERSION={{binaryen}} wasm-pack build --target web --dev --out-dir ../../{{wasm_out}}"

# Production build: npm delegates WASM packaging to the canonical oracle
# exactly once (TASK-716); no separate wasm-release pass before it.
build:
    cd {{frontend}} && npm run build

# Clean all build artifacts
clean:
    rm -rf target {{frontend}}/src/wasm {{frontend}}/dist
    @echo "Cleaned."

# Check Rust compilation without producing output
check:
    cargo check --target wasm32-unknown-unknown

# Install Playwright browser (first time only)
test-install:
    cd {{frontend}} && npx playwright install --with-deps chromium

# Run E2E tests (builds WASM first, then runs Playwright)
test: wasm
    cd {{frontend}} && npx playwright test

# Run E2E tests with visible browser
test-headed: wasm
    cd {{frontend}} && npx playwright test --headed

# Run a specific test file
test-one file: wasm
    cd {{frontend}} && npx playwright test {{file}}

# Run the AI proxy (requires OPENAI_API_KEY env var)
ai-proxy:
    cargo run -p ai-proxy

# Run AI proxy with custom port
ai-proxy-port port="11434":
    cargo run -p ai-proxy -- --port {{port}}

# Run AI proxy unit tests
ai-proxy-test:
    cargo test -p ai-proxy

# Build a release candidate into dist/ (PipelineK; publishes nothing)
release:
    bld rust pipelinek run pipelines/release/release.pipeline.kts

# Build a playable Linux folder from a project reusing the precompiled play-window template (TASK-580); template compiled once, never per project. Extra flags after -- : just build-game <project-dir> <out-dir> -- --run
build-game project_dir out_dir="dist/games/game" *args:
    ./scripts/build-game.sh build --project-dir {{project_dir}} --out {{out_dir}} {{args}}

# Export an immutable TASK-580 build folder into a portable Linux tar.gz by its build id (TASK-582); never rebuilds or publishes, writes <out>.sha256. Consumer proof separately: ./scripts/export-game.sh consumer-test --tar <out.tar.gz>. Extra flags after -- : just export-game <build-dir> <out.tar.gz> -- --force
export-game build_dir out_tar *args:
    ./scripts/export-game.sh export --build-dir {{build_dir}} --out {{out_tar}} {{args}}

# Build the headless scene player (play-scene binary)
play-build:
    cargo build --release -p editor-bevy --bin play-scene

# Play a LUMI level headlessly with its winning input script (verification)
play nivel="1": play-build
    ./target/release/play-scene --scene {{lumi_scene}}/nivel-{{nivel}}.scene.json --script {{lumi_script}}/nivel-{{nivel}}.win.txt

# Play LUMI interactively: builds dev WASM + starts the editor in your browser.
# Then drag examples/lumi/campana/scenes/nivel-<N>.scene.json onto the editor
# window and press Play. Controls: Left/Right (or A/D) move, Space jumps.
jugar nivel="1": wasm
    @echo "Abre http://localhost:5173/?skip-welcome=1 y arrastra {{lumi_scene}}/nivel-{{nivel}}.scene.json sobre la ventana del editor."
    @echo "Pulsa Play y juega con flechas izquierda/derecha (o A/D) y Espacio para saltar."
    cd {{frontend}} && npm run dev
