// Fast deterministic gates, runnable standalone. Subset of ci.yml:
// architecture-fitness job plus the frontend static gates of the
// frontend-lint job. The WASM stage is a prerequisite: engine-bridge.ts
// imports ./wasm/editor_application.js, so tsc cannot pass without it
// (in ci.yml the frontend-lint job needs the wasm-artifact job).
// policy-guard.yml has no local stage: PR-triggered remote guard.
// Local PipelineK runs all stages on this machine's single workspace, so installs and the WASM build are keyed and reused (TASK-183).
pipeline {
    stages {
        // Fails fast when a Playwright spec is executed by no gate (TASK-183).
        stage("spec-inventory") {
            sh("node tools/pipeline-inventory/orphans.mjs")
        }

        stage("architecture-fitness") {
            dir("tools/archcheck") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("wasm-artifact") {
            dir("frontend") {
                sh("k=\$( { find ../crates/editor-wasm ../crates/editor-model ../crates/editor-application \\( -name '*.rs' -o -name 'Cargo.toml' \\) | sort | xargs sha256sum; sha256sum ../Cargo.lock package.json; rustc --version; wasm-pack --version; } | sha256sum | cut -c1-64 ); if [ \"\$(cat src/wasm/.pipeline-key 2>/dev/null)\" = \"\$k\" ] && test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm; then echo 'wasm key match, skipping build:wasm'; else bld rust npm run build:wasm && printf '%s\\n' \"\$k\" > src/wasm/.pipeline-key; fi")
                sh("test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm")
            }
        }

        stage("frontend-static-gates") {
            dir("frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npx prettier --write src/wasm/*.d.ts")
                sh("npm run lint")
                sh("npm run format:check")
                sh("npx tsc --noEmit")
                sh("npx tsc --noEmit --strict --skipLibCheck --target ES2022 --module ESNext --moduleResolution bundler --esModuleInterop tests/helpers/scene-api-fake.ts tests/task17-sceneapi-fake.spec.ts tests/helpers/asset-api-fake.ts tests/helpers/logic-api-fake.ts tests/task18-asset-logic-fake.spec.ts tests/task18-asset-logic-api.spec.ts")
            }
        }
    }
}
