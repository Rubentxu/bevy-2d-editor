// Full local CI authority for this repo. Local PipelineK is the only
// CI here: there is no .github/workflows/ (deleted; see
// docs/branch-protection.md) and no remote policy-guard.
// Local PipelineK runs all stages on this machine's single workspace, so installs are reused and the WASM build delegates invalidation to cargo fingerprints (TASK-183, TASK-188).
pipeline {
    stages {
        // Fails fast when a Playwright spec is executed by no gate (TASK-183).
        stage("spec-inventory") {
            sh("node tools/pipeline-inventory/orphans.mjs")
        }

        // TASK-736 (R26 b49): per-test #[ignore] inventory (owner/reason/
        // level/via/provider); NOT_RUN is never counted as PASS.
        stage("ignored-inventory") {
            sh("node tools/pipeline-inventory/ignored-inventory.mjs --check")
        }

        // TASK-478: static declaration vs real Playwright discovery
        // (--list per cohort config; listing discovers, never executes).
        // Outside Quick by design: Quick keeps the subprocess-free
        // static inventory above/there.
        // TASK-500: prepare from a cold checkout before listing. The
        // bounded lock install runs first (npm-ci-if-stale: `npm ci`
        // from frontend/package-lock.json when node_modules is absent
        // or its key is stale, key-match skip when warm — so a warm
        // rerun installs nothing and later stages reuse the tree).
        // The lister then invokes only the local locked binary; with
        // it missing it fails with a named diagnostic instead of an
        // implicit npx download. Browsers are not installed here:
        // --list launches none (that stays in playwright-cohort).
        stage("playwright-discovery") {
            dir("frontend") {
                sh("bash ../tools/npm-ci-if-stale.sh")
            }
            sh("node tools/pipeline-inventory/playwright-discovery.mjs")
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
                sh("bash ../npm-ci-if-stale.sh")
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
                sh("bash ../npm-ci-if-stale.sh")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("cargo-graph") {
            dir("tools/archcheck-cargo") {
                sh("bash ../npm-ci-if-stale.sh")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("globals-inventory") {
            dir("tools/archcheck-globals") {
                sh("bash ../npm-ci-if-stale.sh")
                sh("npm run check")
                sh("npm test")
            }
        }

        stage("frontend-bridge") {
            dir("tools/archcheck-frontend") {
                sh("bash ../npm-ci-if-stale.sh")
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
                sh("bash ../tools/npm-ci-if-stale.sh")
                sh("npx prettier --write src/wasm/*.d.ts")
                sh("npm run lint")
                sh("npm run format:check")
                sh("npx tsc --noEmit")
                // TASK-477: evidence that the general check above passed on
                // this exact tree (tsconfig + lockfile + src/), reused by
                // frontend-build below instead of repeating tsc there. The
                // marker lives in node_modules/.cache: npm ci (stale key)
                // wipes it, and any tree change breaks the hash match, so
                // the build stage falls back to running tsc itself.
                sh("mkdir -p node_modules/.cache && { cat tsconfig.json package-lock.json; find src -type f -print0 | sort -z | xargs -0 sha256sum; } | sha256sum | cut -d' ' -f1 > node_modules/.cache/task477-tsc-general.hash")
                sh("npx tsc --noEmit --strict --skipLibCheck --target ES2022 --module ESNext --moduleResolution bundler --esModuleInterop src/vite-env.d.ts tests/helpers/scene-api-fake.ts tests/task17-sceneapi-fake.spec.ts tests/helpers/asset-api-fake.ts tests/helpers/logic-api-fake.ts tests/task18-asset-logic-fake.spec.ts tests/task18-asset-logic-api.spec.ts")
            }
        }

        // TASK-477: in sequential Full the general tsc already ran in
        // frontend-static-gates on this same tree (same dir, tsconfig
        // noEmit:true makes the old prefix here an exact repeat); skip it
        // only when the hash marker matches the current tree. Isolated
        // runs of this stage have no marker (or a stale one) and still
        // typecheck below. The dist-absent guard in playwright-cohort
        // keeps its own tsc+vite rebuild. Measurement (5 paired hot
        // runs, 2026-12-26): tsc median 9.67s; this step 24.51s -> 14.84s.
        stage("frontend-build") {
            dir("frontend") {
                sh("bash ../tools/npm-ci-if-stale.sh")
                sh("hash=${'$'}({ cat tsconfig.json package-lock.json; find src -type f -print0 | sort -z | xargs -0 sha256sum; } | sha256sum | cut -d' ' -f1); marker=node_modules/.cache/task477-tsc-general.hash; if [ -f \"${'$'}marker\" ] && [ \"${'$'}(cat \"${'$'}marker\")\" = \"${'$'}hash\" ]; then echo \"TASK-477: general tsc already passed on this exact tree in frontend-static-gates; skipping repeat\"; else echo \"TASK-477: no matching general-tsc evidence for this tree; running tsc\"; npx tsc || exit 1; fi; npx vite build && node scripts/check-bundle-size.mjs")
            }
        }

        stage("rust-workspace") {
            sh("bld rust cargo fmt --all -- --check")
            sh("bld rust cargo test --workspace --all-targets --release --locked")
            sh("bld rust cargo test -p examples-bevy-harness --release --locked -- --ignored")
            sh("bld rust cargo check -p editor-bevy --target wasm32-unknown-unknown --locked")
            sh("bld rust cargo doc --no-deps -p editor-model -p editor-application")
        }

        // TASK-736 (R26 b49): Clippy no-new-debt ratchet (native/wasm/no-bevy
        // feature profiles). Full keeps every mandatory check above and
        // adds the same ratchet contracts enforces.
        stage("clippy-ratchet") {
            sh(
            """
            set -e
            . tools/alsa-prelude.sh
            node tools/archcheck/clippy-ratchet.mjs --mode native --run
            node tools/archcheck/clippy-ratchet.mjs --mode wasm --run
            node tools/archcheck/clippy-ratchet.mjs --mode no-bevy --run
            """
            )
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
                sh("bash ../tools/npm-ci-if-stale.sh")
                // Local authority: browsers are preinstalled on this machine and
                // --with-deps needs passwordless sudo, which this host lacks.
                // There is no remote runner in this repo; PipelineK local does not need it.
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
                // TASK-554: the three specs whose declared config is a
                // dedicated-port focal launcher (bundle bytes over
                // scripts/serve-bundle.mjs, never the shared :5173 dev
                // server; TASK-523 walks two vite origins) run here
                // titular-only, after dist exists. Their focal configs
                // remain the launchers (TASK-275/383 pattern).
                sh("bld e2e npx playwright test --config=playwright.task522.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task529.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task523.config.ts tests/task523-project-backup.spec.ts")
                // TASK-574: R15 LUMI specs whose bodies hardcode their
                // own vite origins cannot run on the shared :5173 cohort
                // server — task565 proves survival across TWO origins
                // (53175/53177, TASK-523 pattern) and task567 navigates
                // to its 53167 origin explicitly. They run titular-only
                // under their focal configs (own ports; :5173 untouched).
                sh("bld e2e npx playwright test --config=playwright.task565.config.ts tests/task565-lumi-restore.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.task567.config.ts tests/task567-lumi-animation.spec.ts")
                // TASK-592: R16 specs whose bodies hardcode their own
                // vite origins cannot run on the shared :5173 cohort
                // server — task581 proves the play package across TWO
                // origins (53181/53182, TASK-523 pattern) and task586
                // executes the dialog commands natively from its 53586
                // origin. They run titular-only under their focal
                // configs (own ports; :5173 untouched).
                sh("bld e2e npx playwright test --config=playwright.task581.config.ts tests/task581-play-window.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.task586.config.ts tests/task586-build-export.spec.ts")
                // TASK-642: R22 orphan specs wired titular-only under
                // their focal configs (own vite ports 53595/53619 +
                // mock-ai-proxy webServer, never the shared :5173
                // cohort server; TASK-592 pattern). task595 declares
                // its titular file via testMatch; task619 names it
                // explicitly (its focal config has no testMatch).
                sh("bld e2e npx playwright test --config=playwright.task595.config.ts tests/task595-logic-degraded-recovery.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.task619.config.ts tests/task619-ux-loop.spec.ts")
                // TASK-809: gravity nivel-1 platform/ground scale fix —
                // focal config on its own vite port 53809, titular file
                // (TASK-592/642 dedicated-step pattern; :5173 untouched).
                sh("bld e2e npx playwright test --config=playwright.task809.config.ts tests/task809-gravedad-scale.spec.ts")
                // TASK-820: Studio E2-01 sprite stroke/regenerate
                // focal spec — focal config on its own vite port
                // 53820, titular file (TASK-592/642/809 dedicated-step
                // pattern; :5173 untouched). Wired by declaration so
                // the suite inventory no longer reports it orphan.
                sh("bld e2e npx playwright test --config=playwright.task820.config.ts tests/task820-sprite-stroke.spec.ts")
                // TASK-821: Studio E2-02 guarded atlas repack
                // focal spec — focal config on its own vite port
                // 53821, titular file (TASK-592/642/809 dedicated-step
                // pattern; :5173 untouched). Wired by declaration so
                // the suite inventory no longer reports it orphan.
                sh("bld e2e npx playwright test --config=playwright.task821.config.ts tests/task821-atlas-repack.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts")
            }
        }
    }
}
