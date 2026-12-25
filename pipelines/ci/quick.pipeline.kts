// Quick gate (TASK-295, audit 2026-12 H6/§3; TASK-204 R1 §6 objective:
// ≤60 s warm). Trimmed to proportional fast feedback: the single
// superset inventory, compile-only validation of this pipeline alone,
// the frontend node proofs (TASK-331), and the pure-model lib tests (1 binary to freshen/link instead of
// ~21: lib + 19 tests/ targets + doctests). Everything removed here
// still runs in pipelines/gates/contracts.pipeline.kts (orphans.mjs
// stays explicit there and in full; budget, inventory tool tests and
// the validates of the other pipelines run there, as does the full
// editor-model suite incl. tests/ + doctests) — nothing is deleted,
// it moves up a tier. Budgets (TASK-295 objectives, TASK-262 method:
// warm = prebuilt $PWD/target, cold = fresh mktemp CARGO_TARGET_DIR):
// warm ≤15 s, cold ≤60 s. Measured (TASK-334, docs/testing/pyramid.md):
// steady warm legs sum ~5.6 s (inventory 0.307 s + validate 3.037 s +
// editor-model-lib 0.645 s + frontend-node-tests ~0.14 s since the
// TASK-386 esbuild bundle; ~1.56 s under the old tsc-CJS compile) and
// the cold editor-model-lib leg alone is 34.194 s in a fresh mktemp
// target — both inside the objectives on the successful path. The
// literal gate walls 9.628 s warm / 9.474 s cold recorded in
// budget-baseline.json were FAILURE walls from the TASK-329→386
// frontend-node-tests breakage (see that stage's note); budget.mjs's
// operational top is 30 s warm (~3x the measured warm proxy). The cold cost remains a
// compile-cache property of the shared $PWD/target (TASK-243); no new
// cache infrastructure is proposed.
pipeline {
    stages {
        // Superset inventory (specs+rust+tools+gallery, TASK-244);
        // replaces the separate orphans.mjs stage removed from quick
        // (orphans.mjs stays explicit in contracts/full).
        // TASK-402: capture the tree fingerprint BEFORE any check runs;
        // record-quick-receipt below refuses to mint unless the tree at
        // mint time is byte-identical, so mid-run edits invalidate the
        // evidence instead of being silently blessed by an end-of-run
        // fingerprint. Capture failure is red (strict minting site).
        stage("suite-inventory") {
            sh(
            """
            set -e
            tools/pipeline-receipts/capture-start-tree.sh target/pipeline-receipts/.quick-start.tree || { echo "ERROR suite-inventory: cannot capture start tree fingerprint; gate aborted (no receipt will be minted)"; exit 1; }
            node tools/pipeline-inventory/inventory.mjs
            """
            )
        }

        // Only this pipeline: 1 startup instead of 5. The other
        // pipelines are validated in contracts (pipelines-validate).
        stage("pipelines-validate") {
            sh("pipelinek validate --compile-only pipelines/ci/quick.pipeline.kts")
        }

        // TASK-331: headless frontend node proofs (no browser, no
        // Playwright, no test framework): the WebMCP adapter/gateway
        // regression suite (incl. the Rust-generated TS↔Rust
        // wire-contract golden check) and the dock-prefs migration
        // proof. TASK-386: one esbuild bundle step (already in
        // node_modules via vite) instead of the TASK-331 tsc-CJS
        // compile: since TASK-329 (59652db) EditorGateway imports
        // engine-bridge, whose import.meta.env.DEV gate is illegal
        // in tsc CommonJS output (TS1343/TS2339) and reddened this
        // stage and the whole gate before the Rust leg ran.
        // esbuild resolves the graph to CJS and the --define folds
        // import.meta.env.DEV to false for the node bundle (the
        // proofs never invoke the browser bridge; the WASM glue
        // stays external for the same reason). One compile step,
        // plain node runs, set -e propagates any failure; no
        // NODE_PATH (the bundle carries react), mirroring the tsc
        // outdir layout (services/, hooks/). engine-bridge.ts is
        // untouched, so the Vite DEV gate for __editorTest__ and
        // the TASK-329 production surface are unchanged; the full
        // frontend typecheck still runs in the build tier (the
        // frontend build script runs tsc before vite build).
        // Measured warm (TASK-386): compile ~0.03 s + runs ~0.12 s
        // — budget <=3 s warm kept.
        stage("frontend-node-tests") {
            sh(
            """
            set -e
            OUT=${'$'}(mktemp -d)
            trap 'rm -rf "${'$'}OUT"' EXIT
            frontend/node_modules/.bin/esbuild frontend/src/services/webmcp-adapter.test.ts frontend/src/hooks/useDockPrefs.migration.test.ts --bundle --platform=node --format=cjs --outdir="${'$'}OUT" --define:import.meta.env.DEV=false --external:./wasm/editor_application.js
            node "${'$'}OUT/services/webmcp-adapter.test.js"
            node "${'$'}OUT/hooks/useDockPrefs.migration.test.js"
            """
            )
        }

        // Only src/ unit tests (--lib, 1 binary). The full
        // editor-model suite (tests/ + doctests) runs in contracts
        // (editor-model-tests stage).
        stage("editor-model-lib") {
            sh("bld rust cargo test -p editor-model --lib --locked")
        }

        // TASK-296 receipt for cross-gate reuse, written only on green.
        // Key = HEAD + treeKey (tools/pipeline-receipts/tree-key.sh;
        // TASK-390 hashes untracked content, TASK-396 extracted the shell).
        // TASK-402: minted solely via record-receipt.sh — atomic publish
        // (temp + rename, self-validated), strict on fingerprint capture
        // failure, and refused when the tree changed since the start
        // stamp captured by suite-inventory (red; no receipt recorded).
        stage("record-quick-receipt") {
            sh(
            """
            set -e
            tools/pipeline-receipts/record-receipt.sh target/pipeline-receipts/quick.json pipelines/ci/quick.pipeline.kts '["inventory","pipelines-validate","frontend-node-tests","editor-model-lib"]' '' target/pipeline-receipts/.quick-start.tree || { echo "ERROR record-quick-receipt: receipt NOT recorded (see cause above); quick evidence NOT minted"; exit 1; }
            """
            )
        }
    }
}
