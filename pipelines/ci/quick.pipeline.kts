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
// editor-model-lib 0.645 s + frontend-node-tests ~1.56 s when green) and
// the cold editor-model-lib leg alone is 34.194 s in a fresh mktemp
// target — both inside the objectives on the successful path. The gate
// currently aborts at frontend-node-tests (see that stage's note), so
// the literal gate walls 9.628 s warm / 9.474 s cold are FAILURE walls
// recorded in budget-baseline.json; budget.mjs's operational top is
// 30 s warm (~3x the measured warm proxy). The cold cost remains a
// compile-cache property of the shared $PWD/target (TASK-243); no new
// cache infrastructure is proposed.
pipeline {
    stages {
        // Superset inventory (specs+rust+tools+gallery, TASK-244);
        // replaces the separate orphans.mjs stage removed from quick
        // (orphans.mjs stays explicit in contracts/full).
        stage("suite-inventory") {
            sh("node tools/pipeline-inventory/inventory.mjs")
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
        // proof. One tsc compile of both entry points to a temp CJS
        // dir (the recipe documented in webmcp-adapter.test.ts),
        // then plain node runs; NODE_PATH resolves react for the
        // dock graph from the temp dir. set -e: any tsc or node
        // failure fails the stage. Warm wall measured 1.57 s
        // (compile-dominated; runs ~0.07 s + ~0.04 s) — budget
        // <=3 s warm. RED since TASK-329 (59652db): EditorGateway now
        // imports engine-bridge, whose import.meta.env is illegal
        // under --module commonjs (TS1343/TS2339), so this stage —
        // and with it the whole quick gate — fails before the Rust
        // leg runs. Pre-existing at TASK-334's base; fix belongs to
        // the stage/import owners (TASK-329/331). See pyramid.md.
        stage("frontend-node-tests") {
            sh(
            """
            set -e
            OUT=${'$'}(mktemp -d)
            trap 'rm -rf "${'$'}OUT"' EXIT
            frontend/node_modules/.bin/tsc frontend/src/services/webmcp-adapter.test.ts frontend/src/hooks/useDockPrefs.migration.test.ts --outDir "${'$'}OUT" --module commonjs --target es2022 --moduleResolution node10 --strict --skipLibCheck --esModuleInterop
            NODE_PATH="${'$'}PWD/frontend/node_modules" node "${'$'}OUT/services/webmcp-adapter.test.js"
            NODE_PATH="${'$'}PWD/frontend/node_modules" node "${'$'}OUT/hooks/useDockPrefs.migration.test.js"
            """
            )
        }

        // Only src/ unit tests (--lib, 1 binary). The full
        // editor-model suite (tests/ + doctests) runs in contracts
        // (editor-model-tests stage).
        stage("editor-model-lib") {
            sh("bld rust cargo test -p editor-model --lib --locked")
        }

        // TASK-296 (audit 2026-12 H7): receipt for cross-gate reuse.
        // Written only when reached (every stage above green; PipelineK
        // aborts on failure). Key = HEAD + working-tree fingerprint
        // (tracked diff + porcelain status): contracts reuses the
        // inventory/orphans evidence only for that exact revision+tree,
        // anything else runs the checks in full. Receipt lives under
        // target/ (already gitignored build output, never committed).
        stage("record-quick-receipt") {
            sh(
            """
            mkdir -p target/pipeline-receipts
            head=${'$'}(git rev-parse HEAD)
            tree=${'$'}({ git diff HEAD; git status --porcelain; } | sha256sum | cut -c1-64)
            printf '{"head":"%s","treeKey":"%s","checks":["inventory","pipelines-validate","frontend-node-tests","editor-model-lib"],"source":"pipelines/ci/quick.pipeline.kts"}\n' "${'$'}head" "${'$'}tree" > target/pipeline-receipts/quick.json
            echo "RECEIPT quick recorded: target/pipeline-receipts/quick.json head=${'$'}head tree=${'$'}tree checks=inventory,pipelines-validate,frontend-node-tests,editor-model-lib"
            """
            )
        }
    }
}
