// Quick gate (TASK-204, R1 §6 objective: ≤60 s warm). Proportional
// fast feedback only: spec inventory, pipeline validation and the
// pure-model test suite. The full authority stays in
// pipelines/ci/full.pipeline.kts; nothing here runs the workspace.
pipeline {
    stages {
        // Fails fast when a Playwright spec is executed by no gate (TASK-183).
        stage("spec-inventory") {
            sh("node tools/pipeline-inventory/orphans.mjs")
        }

        // TASK-244: superset inventory (Rust targets + tool suites);
        // additive — the spec check above is unchanged.
        stage("suite-inventory") {
            sh("node tools/pipeline-inventory/inventory.mjs")
        }

        stage("pipelines-validate") {
            sh("for f in pipelines/ci/full.pipeline.kts pipelines/ci/quick.pipeline.kts pipelines/gates/contracts.pipeline.kts pipelines/maintenance/performance.pipeline.kts pipelines/release/release.pipeline.kts; do echo \"validate --compile-only \$f\"; pipelinek validate --compile-only \$f || exit 1; done")
        }

        stage("editor-model-tests") {
            sh("bld rust cargo test -p editor-model --locked")
        }
    }
}
