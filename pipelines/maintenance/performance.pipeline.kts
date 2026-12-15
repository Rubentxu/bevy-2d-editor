// Daily performance cohort (playwright.performance.config.ts, TASK-110).
// Non-blocking by design: a budget regression downgrades to UNSTABLE via
// warnError instead of failing the run. Thresholds live in the specs.
pipeline {
    stages {
        stage("wasm-artifact") {
            dir("frontend") {
                sh("bld rust npm run build:wasm")
                sh("test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm")
            }
        }

        stage("performance") {
            dir("frontend") {
                sh("npm ci")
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
