// Fast deterministic gates, runnable standalone. Subset of ci.yml:
// architecture-fitness job plus the frontend static gates of the
// frontend-lint job. The WASM stage is a prerequisite: engine-bridge.ts
// imports ./wasm/editor_application.js, so tsc cannot pass without it
// (in ci.yml the frontend-lint job needs the wasm-artifact job).
// policy-guard.yml has no local stage: PR-triggered remote guard.
pipeline {
    stages {
        stage("architecture-fitness") {
            dir("tools/archcheck") {
                sh("npm ci")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("wasm-artifact") {
            dir("frontend") {
                sh("bld rust npm run build:wasm")
                sh("test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm")
            }
        }

        stage("frontend-static-gates") {
            dir("frontend") {
                sh("npm ci")
                sh("npx prettier --write src/wasm/*.d.ts")
                sh("npm run lint")
                sh("npm run format:check")
                sh("npx tsc --noEmit")
                sh("npx tsc --noEmit --strict --skipLibCheck --target ES2022 --module ESNext --moduleResolution bundler --esModuleInterop tests/helpers/scene-api-fake.ts tests/task17-sceneapi-fake.spec.ts tests/helpers/asset-api-fake.ts tests/helpers/logic-api-fake.ts tests/task18-asset-logic-fake.spec.ts tests/task18-asset-logic-api.spec.ts")
            }
        }
    }
}
