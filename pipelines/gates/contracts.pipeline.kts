// Fast deterministic gates, runnable standalone. Subset of ci.yml:
// architecture-fitness job plus the frontend static gates of the
// frontend-lint job, the orphan/spec inventories and their tool tests
// (TASK-183, TASK-244), the wasm-build oracle tests (TASK-243), the
// test-budget check against the versioned baseline (TASK-262), the
// impact-selection plan (TASK-298), the
// gallery corpus (TASK-272), and the stages moved up from the trimmed
// quick gate (TASK-295: validates of every pipeline + the full
// editor-model suite incl. tests/ + doctests). The WASM stage is a prerequisite: engine-bridge.ts
// imports ./wasm/editor_application.js, so tsc cannot pass without it
// (in ci.yml the frontend-lint job needs the wasm-artifact job).
// policy-guard.yml has no local stage: PR-triggered remote guard.
// Local PipelineK runs all stages on this machine's single workspace, so installs are reused and the WASM build delegates invalidation to cargo fingerprints (TASK-183, TASK-188).
pipeline {
    stages {
        // TASK-296 (audit 2026-12 H7): cross-gate receipt reuse. The
        // quick gate's suite-inventory is a superset of orphans.mjs
        // (same spec-coverage model), so a quick receipt for the exact
        // current HEAD + working-tree fingerprint (target/
        // pipeline-receipts/quick.json, written by quick's final stage
        // only on green) proves both checks for this revision: log an
        // explicit REUSE line and skip. Missing/stale/other-revision
        // receipt → run in full. Evidence is never reused across
        // revisions or tree states.
        // Fails fast when a Playwright spec is executed by no gate (TASK-183).
        stage("spec-inventory") {
            sh(
            """
            head=${'$'}(git rev-parse HEAD)
            tree=${'$'}({ git diff HEAD; git status --porcelain; } | sha256sum | cut -c1-64)
            r=target/pipeline-receipts/quick.json
            if [ -f "${'$'}r" ] && grep -qF "\"head\":\"${'$'}head\"" "${'$'}r" && grep -qF "\"treeKey\":\"${'$'}tree\"" "${'$'}r" && grep -qF '"inventory"' "${'$'}r"; then
              echo "REUSE spec-inventory: quick receipt ${'$'}r valid for head=${'$'}head tree=${'$'}tree; inventory superset already green for this exact revision, skipping orphans.mjs"
            else
              echo "RUN spec-inventory: no valid quick receipt for head=${'$'}head tree=${'$'}tree (missing, stale, or other revision); running orphans.mjs in full"
              node tools/pipeline-inventory/orphans.mjs || exit 1
            fi
            """
            )
        }

        // TASK-244: superset suite inventory + its own tests (additive).
        stage("suite-inventory-tool-tests") {
            sh("node --test tools/pipeline-inventory/inventory.test.mjs")
        }

        // TASK-296: same receipt gate as spec-inventory above — the
        // quick run already executed this exact command green for
        // this revision+tree; otherwise run it here in full.
        stage("suite-inventory") {
            sh(
            """
            head=${'$'}(git rev-parse HEAD)
            tree=${'$'}({ git diff HEAD; git status --porcelain; } | sha256sum | cut -c1-64)
            r=target/pipeline-receipts/quick.json
            if [ -f "${'$'}r" ] && grep -qF "\"head\":\"${'$'}head\"" "${'$'}r" && grep -qF "\"treeKey\":\"${'$'}tree\"" "${'$'}r" && grep -qF '"inventory"' "${'$'}r"; then
              echo "REUSE suite-inventory: quick receipt ${'$'}r valid for head=${'$'}head tree=${'$'}tree; inventory already green for this exact revision, skipping inventory.mjs"
            else
              echo "RUN suite-inventory: no valid quick receipt for head=${'$'}head tree=${'$'}tree (missing, stale, or other revision); running inventory.mjs in full"
              node tools/pipeline-inventory/inventory.mjs || exit 1
            fi
            """
            )
        }

        // TASK-262: suite counts must not drop below the versioned baseline
        // (budget-baseline.json); orphans or coverage loss fail the gate.
        stage("test-budget") {
            sh("node tools/pipeline-inventory/budget.mjs --check")
        }

        // TASK-298 (audit 2026-12 H9): wire the impact selector as a
        // print-only planner. selection.mjs only prints the JSON plan
        // for the paths changed vs HEAD (tracked diff + untracked);
        // none of the printed commands is executed here, so this stage
        // informs without altering the gate verdict (a selector crash
        // still fails the stage). Uncertainty falls back to the full
        // workspace plan inside the selector itself.
        stage("impact-selection-plan") {
            sh(
            """
            echo "PLAN impact-selection: selection.mjs plan for changed paths vs HEAD (informational only; printed commands are NOT executed)"
            files=${'$'}({ git diff --name-only HEAD; git ls-files --others --exclude-standard; } | paste -sd, -)
            if [ -n "${'$'}files" ]; then
              echo "changed paths vs HEAD: ${'$'}files"
              node tools/pipeline-inventory/selection.mjs --files "${'$'}files" || exit 1
            else
              echo "changed paths vs HEAD: (none; selector falls back to the full plan)"
              node tools/pipeline-inventory/selection.mjs || exit 1
            fi
            echo "PLAN impact-selection: informational only, no planned command was executed"
            """
            )
        }

        // TASK-295 (audit H6/§3): the quick gate now validates only
        // itself (1 startup instead of 5); every pipeline is
        // compile-checked here so a standalone contracts run loses no
        // validate coverage (quick included again — negligible here).
        stage("pipelines-validate") {
            sh("for f in pipelines/ci/full.pipeline.kts pipelines/ci/quick.pipeline.kts pipelines/gates/contracts.pipeline.kts pipelines/maintenance/performance.pipeline.kts pipelines/release/release.pipeline.kts; do echo \"validate --compile-only \$f\"; pipelinek validate --compile-only \$f || exit 1; done")
        }

        // TASK-295 (audit H6/§3): full editor-model suite moved up
        // from quick (which now runs only `--lib`, 1 binary): the
        // tests/ integration targets + doctests run here with the
        // exact command the quick gate used before the trim.
        stage("editor-model-tests") {
            sh("bld rust cargo test -p editor-model --locked")
        }

        // TASK-272: every gallery entry executed as a corpus fixture
        // over the TASK-255 core (resolve → preview writes nothing →
        // instantiate on a temp project → state assert + roundtrip);
        // a drifted live package fails here naming the entry. The full
        // gate also covers this target via its workspace step.
        stage("gallery-corpus") {
            sh("bld rust cargo test -p editor-application --test gallery_corpus --locked")
        }

        // TASK-291 (audit 2026-12 H2): the OpenSandbox provider tests are
        // #[ignore]d (code_mode 11 + generators 5 attribute tests; the
        // audit grep count of 12+6 also matched one doc-comment mention
        // in each file) and ran in no gate. They run here with
        // `-- --ignored`, gated by the provider env the tests already
        // read (`TASK189_TEST_OPENSANDBOX_URL`, plus
        // `TASK189_TEST_OPENSANDBOX_API_KEY` for a non-default key; the
        // tests fall back to the documented local server/key when the
        // key var is unset). Without the URL env the stage prints a
        // visible SKIP line naming the not-run tests and exits 0 — the
        // PipelineK DSL has no stage-skip state, so the sh output is
        // the distinguishable signal (never a silent green). The one
        // code_mode test that additionally needs TASK195_SDK_BUNDLE_DIR
        // is skipped visibly (libtest --skip) when only the URL is set.
        stage("opensandbox-provider-tests") {
            sh(
            """
            if [ -z "${'$'}TASK189_TEST_OPENSANDBOX_URL" ]; then
              echo 'SKIP opensandbox-provider-tests: TASK189_TEST_OPENSANDBOX_URL not set; ignored OpenSandbox provider tests NOT RUN (code_mode 11 + generators 5; docs/code-mode-opensandbox.md)'
            else
              echo 'RUN opensandbox-provider-tests: TASK189_TEST_OPENSANDBOX_URL set; running ignored OpenSandbox provider tests (--ignored)'
              bld rust cargo test -p editor-application --test generators --locked -- --ignored || exit 1
              if [ -n "${'$'}TASK195_SDK_BUNDLE_DIR" ]; then
                bld rust cargo test -p editor-application --test code_mode --locked -- --ignored || exit 1
              else
                echo 'SKIP opensandbox-sdk-bundle: TASK195_SDK_BUNDLE_DIR not set; sdk_bundle_program_runs_inside_sandbox NOT RUN (every other code_mode ignored test runs)'
                bld rust cargo test -p editor-application --test code_mode --locked -- --ignored --skip sdk_bundle_program_runs_inside_sandbox || exit 1
              fi
            fi
            """
            )
        }

        stage("architecture-fitness") {
            dir("tools/archcheck") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npm run check")
                sh("npm test")
            }
        }

        // The packaging oracle's own tests: invalidation and stale-artifact detection (TASK-243).
        stage("wasm-build-tool-tests") {
            sh("node --test tools/wasm-build/wasm-build.test.mjs")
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
    }
}
