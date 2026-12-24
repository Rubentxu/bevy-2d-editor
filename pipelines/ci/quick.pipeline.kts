// Quick gate (TASK-295, audit 2026-12 H6/§3; TASK-204 R1 §6 objective:
// ≤60 s warm). Trimmed to proportional fast feedback: the single
// superset inventory, compile-only validation of this pipeline alone,
// and the pure-model lib tests (1 binary to freshen/link instead of
// ~21: lib + 19 tests/ targets + doctests). Everything removed here
// still runs in pipelines/gates/contracts.pipeline.kts (orphans.mjs
// stays explicit there and in full; budget, inventory tool tests and
// the validates of the other pipelines run there, as does the full
// editor-model suite incl. tests/ + doctests) — nothing is deleted,
// it moves up a tier. Budgets (TASK-295, TASK-262 method: bash
// TIMEFORMAT, warm = prebuilt $PWD/target, cold = fresh mktemp
// CARGO_TARGET_DIR): warm ≤15 s, cold ≤60 s. The cold cost remains a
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
            printf '{"head":"%s","treeKey":"%s","checks":["inventory","pipelines-validate","editor-model-lib"],"source":"pipelines/ci/quick.pipeline.kts"}\n' "${'$'}head" "${'$'}tree" > target/pipeline-receipts/quick.json
            echo "RECEIPT quick recorded: target/pipeline-receipts/quick.json head=${'$'}head tree=${'$'}tree checks=inventory,pipelines-validate,editor-model-lib"
            """
            )
        }
    }
}
