// Full local CI authority for this repo. Mirrors the job graph of
// .github/workflows/ci.yml. policy-guard.yml has no local stage: it is a
// PR-triggered remote guard (needs a PR number and forge API access).
// Local PipelineK runs all stages on this machine's single workspace, so installs are reused and the WASM build delegates invalidation to cargo fingerprints (TASK-183, TASK-188).
pipeline {
    stages {
        // Fails fast when a Playwright spec is executed by no gate (TASK-183).
        stage("spec-inventory") {
            sh("node tools/pipeline-inventory/orphans.mjs")
        }

        // TASK-328: dependency audits. cargo audit fails on any
        // vulnerability not excepted in .cargo/audit.toml (justifications
        // live in deny.toml [advisories]); npm audit fails at high.
        // Both need network on the runs that refresh their advisory
        // sources: the RustSec DB (git) and the npm audit endpoint.
        stage("dependency-audit") {
            sh("bld rust cargo audit")
            dir("frontend") {
                sh("npm audit --audit-level=high")
            }
        }

        stage("docs-check") {
            dir("tools/docs-check") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("editor-model-purity") {
            sh("bld rust cargo build -p editor-model --locked")
            sh("bld rust cargo build -p editor-model --target wasm32-unknown-unknown --locked")
            sh(
            """
            if awk '
              /^\[(dependencies|target\..*\.dependencies)\]$/ { in_dep=1; next }
              /^\[/ { in_dep=0; next }
              in_dep && /^[[:space:]]*(bevy|wasm-bindgen|web-sys|js-sys)[[:space:]]*=/ {
                print "ERROR: editor-model must not depend on bevy or wasm crates: " ${'$'}0
                exit 1
              }
            ' crates/editor-model/Cargo.toml; then
              echo "editor-model dependency sections are free of bevy/wasm crates"
            else
              exit 1
            fi
            """
        )
            // TASK-296 (audit 2026-12 H7): the editor-model test run
            // that used to duplicate the rust-workspace stage below
            // (`cargo test --workspace --all-targets`, which includes
            // editor-model lib + tests/ + doctests) is removed; the
            // purity builds and dependency-section check above stay —
            // they are what the workspace step does not cover (native
            // + wasm32 builds and the bevy/wasm-deps ban).
        }

        stage("architecture-fitness") {
            dir("tools/archcheck") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("cargo-graph") {
            dir("tools/archcheck-cargo") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("globals-inventory") {
            dir("tools/archcheck-globals") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("frontend-bridge") {
            dir("tools/archcheck-frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("wasm-artifact") {
            dir("frontend") {
                // Cargo fingerprints decide rebuilds; packaging logic lives in tools/wasm-build (TASK-243, formerly the TASK-188 inline shell).
                sh("node ../tools/wasm-build/wasm-build.mjs ensure")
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

        stage("frontend-build") {
            dir("frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npx tsc && npx vite build && node scripts/check-bundle-size.mjs")
            }
        }

        stage("rust-workspace") {
            sh("bld rust cargo fmt --all -- --check")
            sh("bld rust cargo test --workspace --all-targets --release --locked")
            sh("bld rust cargo test -p examples-bevy-harness --release --locked -- --ignored")
            sh("bld rust cargo check -p editor-bevy --target wasm32-unknown-unknown --locked")
            sh("bld rust cargo doc --no-deps -p editor-model -p editor-application")
        }

        // TASK-293 (audit 2026-12 H4): composition_lab slow level.
        // The #[ignore]d tests (authored-from-empty spawns the real
        // editor-sdk-server twice; blueprint variants/mechanism build
        // a full Bevy rig App each) no longer run inside the debug
        // focal loop or the workspace step above; they run here,
        // explicitly by name, in --release — the profile the
        // workspace step already gave them. The fast level (headless
        // + BSN + pure blueprint factors) runs by default in any
        // plain `cargo test --test composition_lab`. Filters are
        // explicit names: a bare --ignored would also run the
        // BSN regenerator, which rewrites the committed export.
        stage("composition-lab-slow") {
            sh("bld rust cargo test -p editor-application --test composition_lab --release --locked -- --ignored lab_authored_from_empty_wins_and_reopens_with_rig explorer_blueprint_variants_reproduce_in_bevy creature_blueprint_variants_reproduce_in_bevy mechanism_rig_reproduces_in_bevy")
        }

        // TASK-335: the browser-free fake specs (task17/task18,
        // TASK-297 lane) now run inside the smoke process below (one
        // invocation per cohort): no page fixture anywhere in them, so
        // no browser launches for them, and the smoke cohort already
        // starts Vite. The binding explicit-files tsc gate stays in
        // frontend-static-gates; the real-bridge complements stay in
        // the browser cohorts (AC3 stands).

        stage("playwright-cohort") {
            dir("frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                // Local authority: browsers are preinstalled on this machine and
                // --with-deps needs passwordless sudo, which this host lacks.
                // GH runners needed --with-deps; PipelineK local does not.
                sh("bld e2e npx playwright install chromium")
                // TASK-335: one Playwright process per cohort (smoke,
                // domain, full, a11y, persistence) — 5 test processes in
                // this stage, down from 53. The former per-line file
                // groups and the cohort-*/per-task configs are absorbed
                // as projects of the cohort configs (viewport-pinned
                // wide/w800, single-worker serial/dedicated, task42
                // production preview on 5221); the browser-free fake
                // specs (TASK-297) run inside the smoke process (no
                // page fixture, so no browser launches for them). The
                // two TASK-340 specs, orphaned until now, run in the
                // full "tasks" project. Absorption map, walls and
                // method: docs/testing/pyramid.md (TASK-335).
                sh("bld e2e npx playwright test --config=playwright.smoke.config.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts")
                // TASK-110: formerly orphaned configs wired as separate steps.
                // a11y confesses bounded color-contrast debt (2 .kbd-hint nodes,
                // rule stays active); persistence runs the @persistence cohort
                // (multi-scene/task15 tagged subsets re-run here by design).
                sh("bld e2e npx playwright test --config=playwright.a11y.config.ts")
                sh("bld e2e npx playwright test --config=playwright.persistence.config.ts")
                // dist already built by the frontend-build stage in this workspace; rebuild only if missing (the task42 preview project in the full cohort needs it).
                sh("if [ -f dist/index.html ]; then echo 'dist present, skipping rebuild'; else npx tsc && npx vite build; fi")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts")
            }
        }
    }
}
