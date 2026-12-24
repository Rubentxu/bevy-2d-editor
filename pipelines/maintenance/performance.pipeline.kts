// Daily performance cohort (playwright.performance.config.ts, TASK-110).
// Non-blocking by design: a budget regression downgrades to UNSTABLE via
// warnError instead of failing the run. Thresholds live in the specs.
// Single local workspace: installs are reused and the WASM build delegates invalidation to cargo fingerprints (TASK-183, TASK-188).
pipeline {
    stages {
        stage("wasm-artifact") {
            dir("frontend") {
                // Cargo fingerprints decide rebuilds; packaging logic lives in tools/wasm-build (TASK-243, formerly the TASK-188 inline shell).
                sh("node ../tools/wasm-build/wasm-build.mjs ensure")
                sh("test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm")
            }
        }

        stage("performance") {
            dir("frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                // Local authority: browsers preinstalled; --with-deps needs
                // passwordless sudo, which this host lacks (see full pipeline).
                sh("bld e2e npx playwright install chromium")
                timeout(time = 30, unit = "MINUTES") {
                    warnError("performance budget regression is a perf bug, not a correctness bug") {
                        sh("bld e2e npx playwright test --config=playwright.performance.config.ts")
                    }
                }
            }
        }
    }
}
