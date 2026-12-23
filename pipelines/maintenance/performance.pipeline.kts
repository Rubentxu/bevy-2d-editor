// Daily performance cohort (playwright.performance.config.ts, TASK-110).
// Non-blocking by design: a budget regression downgrades to UNSTABLE via
// warnError instead of failing the run. Thresholds live in the specs.
// Single local workspace: installs and the WASM build are keyed and reused (TASK-183).
pipeline {
    stages {
        stage("wasm-artifact") {
            dir("frontend") {
                sh("k=\$( { find ../crates/editor-wasm ../crates/editor-model ../crates/editor-application \\( -name '*.rs' -o -name 'Cargo.toml' \\) | sort | xargs sha256sum; sha256sum ../Cargo.lock package.json; rustc --version; wasm-pack --version; } | sha256sum | cut -c1-64 ); if [ \"\$(cat src/wasm/.pipeline-key 2>/dev/null)\" = \"\$k\" ] && test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm; then echo 'wasm key match, skipping build:wasm'; else bld rust npm run build:wasm && printf '%s\\n' \"\$k\" > src/wasm/.pipeline-key; fi")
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
