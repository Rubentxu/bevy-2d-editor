// Fast deterministic gates, runnable standalone. Local PipelineK
// gates (this repo has no .github/workflows/):
// architecture-fitness job plus the frontend static gates of the
// frontend-lint job, the orphan/spec inventories and their tool tests
// (TASK-183, TASK-244), the wasm-build oracle tests (TASK-243), the
// test-budget check against the versioned baseline (TASK-262), the
// impact-selection plan (TASK-298), the
// gallery corpus (TASK-272), and the stages moved up from the trimmed
// quick gate (TASK-295: validates of every pipeline + the full
// editor-model suite incl. tests/ + doctests), plus TASK-326: a
// workspace-wide type-check of every target, the full
// editor-application and editor-bevy suites, and a contracts
// receipt in the TASK-296 quick-receipt format. The WASM stage is a prerequisite: engine-bridge.ts
// imports ./wasm/editor_application.js, so tsc cannot pass without it
// (the frontend-static-gates stage therefore runs after wasm-artifact below).
// There is no remote CI or policy-guard in this repo; every gate runs locally.
// Local PipelineK runs all stages on this machine's single workspace, so installs are reused and the WASM build delegates invalidation to cargo fingerprints (TASK-183, TASK-188).
pipeline {
    stages {
        // TASK-296/390/396 receipt reuse: a valid quick receipt for this
        // exact HEAD+treeKey (tools/pipeline-receipts/) proves this check;
        // missing/stale/incompatible evidence falls through to a full run.
        // Fails fast when a Playwright spec is executed by no gate (TASK-183).
        // TASK-402: capture the start-tree stamp for the contracts receipt
        // here (first stage). Capture failures are lenient at this reuse
        // site — full run below — and the mint stage then refuses to
        // publish without a matching stamp. All identity-capture errors
        // degrade to a full run, never to reuse.
        stage("spec-inventory") {
            sh(
            """
            set -e
            set -o pipefail
            tools/pipeline-receipts/capture-start-tree.sh target/pipeline-receipts/.contracts-start.tree pipelines/gates/contracts.pipeline.kts contracts || echo "RUN spec-inventory: start tree fingerprint capture failed; full run follows and minting requires a matching start stamp at the end"
            head=${'$'}(git rev-parse HEAD) || head=''
            tree=${'$'}(tools/pipeline-receipts/tree-key.sh) || tree=''
            r=target/pipeline-receipts/quick.json
            valid=0
            if [ -n "${'$'}head" ] && [ -n "${'$'}tree" ] && [ -f "${'$'}r" ] && node tools/pipeline-receipts/check-quick-receipt.mjs "${'$'}r" "${'$'}head" "${'$'}tree" inventory; then
              valid=1
            fi
            if [ "${'$'}valid" = 1 ]; then
              echo "REUSE spec-inventory: quick receipt ${'$'}r valid for head=${'$'}head tree=${'$'}tree; inventory superset already green for this exact revision, skipping orphans.mjs"
            else
              echo "RUN spec-inventory: no valid quick receipt for head=${'$'}head tree=${'$'}tree (missing, stale, incompatible, failed, or other revision); running orphans.mjs in full"
              node tools/pipeline-inventory/orphans.mjs || exit 1
            fi
            """
            )
        }

        // TASK-244: superset suite inventory + its own tests (additive).
        // TASK-402: the receipt-tooling proof suite rides along here
        // (same stage/checks[] entry; quick budget untouched).
        // TASK-680: both suites always run with separate exit capture
        // (the former `&&` chain silenced the second suite when the
        // first failed); the stage fails at the end if either suite
        // failed. Each suite runs exactly once per gate run; neither
        // has a receipt-reuse path (no quick/contracts checks[] entry
        // covers them), so no evidence-bearing suite is re-executed.
        stage("suite-inventory-tool-tests") {
            sh(
            """
            inv=0; node --test tools/pipeline-inventory/inventory.test.mjs || inv=${'$'}?
            rec=0; node --test tools/pipeline-receipts/receipts.test.mjs || rec=${'$'}?
            if [ "${'$'}inv" -ne 0 ] || [ "${'$'}rec" -ne 0 ]; then
              echo "FAIL suite-inventory-tool-tests: inventory.test.mjs exit=${'$'}inv receipts.test.mjs exit=${'$'}rec (both suites collected; global failure)"
              exit 1
            fi
            echo "PASS suite-inventory-tool-tests: inventory.test.mjs exit=0 receipts.test.mjs exit=0 (both suites collected)"
            """
            )
        }

        // TASK-296/390/396: same receipt gate as spec-inventory above.
        // TASK-402: HEAD capture is lenient here too — any identity error
        // degrades to the full inventory run, never to reuse.
        stage("suite-inventory") {
            sh(
            """
            set -e
            set -o pipefail
            head=${'$'}(git rev-parse HEAD) || head=''
            tree=${'$'}(tools/pipeline-receipts/tree-key.sh) || tree=''
            r=target/pipeline-receipts/quick.json
            valid=0
            if [ -n "${'$'}head" ] && [ -n "${'$'}tree" ] && [ -f "${'$'}r" ] && node tools/pipeline-receipts/check-quick-receipt.mjs "${'$'}r" "${'$'}head" "${'$'}tree" inventory; then
              valid=1
            fi
            if [ "${'$'}valid" = 1 ]; then
              echo "REUSE suite-inventory: quick receipt ${'$'}r valid for head=${'$'}head tree=${'$'}tree; inventory already green for this exact revision, skipping inventory.mjs"
            else
              echo "RUN suite-inventory: no valid quick receipt for head=${'$'}head tree=${'$'}tree (missing, stale, incompatible, failed, or other revision); running inventory.mjs in full"
              node tools/pipeline-inventory/inventory.mjs || exit 1
            fi
            """
            )
        }

        // TASK-736 (R26 b49): every #[ignore] test needs an owned/justified
        // inventory entry (owner/reason/level/via executable/provider) and
        // gate claims are checked against the real pipelines. NOT_RUN is
        // reported as NOT_RUN, never counted as PASS.
        stage("ignored-inventory") {
            sh("node tools/pipeline-inventory/ignored-inventory.mjs --check")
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
        // TASK-326 hardening: exclude frontend/target/ build residue
        // (untracked, not gitignored) and fall back to the selector's
        // full plan when the path list would exceed argv limits —
        // on a dirty tree the raw list (100k+ residue paths) made
        // the spawn itself fail (E2BIG), reddening the whole gate
        // before any real stage ran (observed 2026-12-25).
        stage("impact-selection-plan") {
            sh(
            """
            echo "PLAN impact-selection: selection.mjs plan for changed paths vs HEAD (informational only; printed commands are NOT executed)"
            files=${'$'}({ git diff --name-only HEAD; git ls-files --others --exclude-standard; } | grep -v '^frontend/target/' | paste -sd, -)
            if [ "${'$'}{#files}" -gt 60000 ]; then
              echo "changed paths vs HEAD: list too long (${'$'}{#files} bytes); selector falls back to the full plan"
              node tools/pipeline-inventory/selection.mjs || exit 1
            elif [ -n "${'$'}files" ]; then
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
        // TASK-717: when a valid quick receipt for this exact
        // HEAD+tree already proves the editor-model:lib segment
        // (dev/default, same revision — check-quick-receipt over the
        // shared contract), only the DISJOINT remainder runs here:
        // each tests/ integration target by name plus --doc (cargo
        // `--tests` would re-include the lib binary, so it is never
        // the remainder). The crate has no bin/bench targets, and
        // examples are compile-covered by workspace-check below, so
        // lib (quick receipt) + remainder executed here equals the
        // full suite's executed tests. Any doubt (missing/stale/
        // failed receipt, capture error) runs the full suite above.
        // The check keeps its own identity in the contracts receipt.
        stage("editor-model-tests") {
            sh(
            """
            set -e
            set -o pipefail
            head=${'$'}(git rev-parse HEAD) || head=''
            tree=${'$'}(tools/pipeline-receipts/tree-key.sh) || tree=''
            if [ -n "${'$'}head" ] && [ -n "${'$'}tree" ] && node tools/pipeline-receipts/check-quick-receipt.mjs target/pipeline-receipts/quick.json "${'$'}head" "${'$'}tree" editor-model-lib; then
              echo "REUSE editor-model-tests(partial-lib): quick receipt proves editor-model:lib at head=${'$'}head tree=${'$'}tree (same revision, dev/default); running only the disjoint remainder (integration targets + doctests)"
              for f in crates/editor-model/tests/*.rs; do n=${'$'}(basename "${'$'}f" .rs); echo "RUN editor-model-tests(remainder): cargo test -p editor-model --test ${'$'}n"; bld rust cargo test -p editor-model --test "${'$'}n" --locked || exit 1; done
              for f in crates/editor-model/tests/*/main.rs; do [ -e "${'$'}f" ] || continue; n=${'$'}(basename "${'$'}(dirname "${'$'}f")"); echo "RUN editor-model-tests(remainder): cargo test -p editor-model --test ${'$'}n"; bld rust cargo test -p editor-model --test "${'$'}n" --locked || exit 1; done
              echo "RUN editor-model-tests(remainder): cargo test -p editor-model --doc"
              bld rust cargo test -p editor-model --doc --locked || exit 1
            else
              echo "RUN editor-model-tests: no valid quick receipt for editor-model-lib at head=${'$'}head tree=${'$'}tree (missing, stale, failed, or other revision); running the full editor-model suite"
              bld rust cargo test -p editor-model --locked || exit 1
            fi
            """
            )
        }

        // TASK-326 (audit 2026-12 R2): type-check EVERY workspace
        // target (lib + bins + tests/ + examples + benches) so
        // compile breaks in suites no fast tier compiled before
        // (TASK-305 E0063 in the editor-code-mode test Cli, TASK-309
        // E0599 in editor-bevy tests) fail here instead of rotting
        // on main until the full gate. Compile-only: executes no
        // test code (the suites run in the two stages below).
        // Cold/warm walls: docs/testing/pyramid.md (TASK-326).
        // ALSA prelude: house pattern is caller-env PKG_CONFIG_PATH
        // pass-through; this only fills the gap visibly when
        // alsa.pc is absent but the runtime lib is present.
        stage("workspace-check") {
            sh(
            """
            . tools/alsa-prelude.sh
            bld rust cargo check --workspace --all-targets --locked
            """
            )
        }

        // TASK-736 (R26 b49): Clippy no-new-debt ratchet per mode/feature
        // set and per file/lint. Baseline entries are justified (owner +
        // reason, shrink-only); new Clippy debt fails. Modes: native
        // workspace default features/all targets, wasm32 shipped libs
        // with default features, and the no-bevy interpretation profile
        // (editor-application/gameplay-runtime/editor-semantic-cohort
        // --no-default-features --lib). --cap-lints warn keeps the
        // pre-existing deny-level lint reportable instead of aborting
        // downstream crates; compile errors still fail.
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

        // TASK-326: full editor-application suite (lib unit tests +
        // every tests/ integration target + doctests). Before this
        // stage only gallery_corpus ran in contracts; the rest lived
        // solely in the full gate's workspace step. Same ALSA
        // prelude as workspace-check (adapter-linked targets). The
        // editor-bevy build first freshens the sibling binaries
        // (editor-scene-cli/-mcp-server/-sdk-server) that these
        // tests spawn via the CARGO_BIN_EXE sibling fallback in the
        // shared target dir: `-p editor-application` alone never
        // rebuilds cross-crate bins, so a stale/WIP sibling would
        // silently be tested instead (observed 2026-12-25, TASK-326
        // measurement: capabilities inventory mismatch).
        stage("editor-application-tests") {
            sh(
            """
            . tools/alsa-prelude.sh
            bld rust cargo build -p editor-bevy --locked || exit 1
            bld rust cargo test -p editor-application --locked || exit 1
            mkdir -p target/pipeline-receipts
            head=${'$'}(git rev-parse HEAD) || head=''
            tree=${'$'}(tools/pipeline-receipts/tree-key.sh) || tree=''
            run_id=${'$'}(grep -o 'run-[0-9]*-[0-9]*-[0-9a-f]*' target/pipeline-receipts/.contracts-start.tree 2>/dev/null | head -n 1)
            printf 'PASS head=%s tree=%s runId=%s\n' "${'$'}head" "${'$'}tree" "${'$'}run_id" > target/pipeline-receipts/.editor-application-tests.status
            echo "EVIDENCE editor-application-tests: PASS recorded head=${'$'}head tree=${'$'}tree runId=${'$'}run_id (this full run includes the editor-application:gallery_corpus segment, TASK-717)"
            """
            )
        }

        // TASK-326: full editor-bevy suite (lib unit tests + every
        // tests/ integration target). Before this stage no
        // editor-bevy target ran in contracts at all. Same ALSA
        // prelude as workspace-check (bevy audio dev-deps link
        // alsa-sys).
        stage("editor-bevy-tests") {
            sh(
            """
            . tools/alsa-prelude.sh
            bld rust cargo test -p editor-bevy --locked
            """
            )
        }

        // TASK-272: every gallery entry executed as a corpus fixture
        // over the TASK-255 core (resolve → preview writes nothing →
        // instantiate on a temp project → state assert + roundtrip);
        // a drifted live package fails here naming the entry. The full
        // gate also covers this target via its workspace step.
        // TASK-717: the editor-application-tests stage above is a
        // superset (lib+tests+doc incl. the gallery_corpus target,
        // dev/default — see CHECK_COVERAGE in receipt-contract.mjs)
        // and records PASS evidence bound to this run's stamp runId +
        // HEAD+tree. When that evidence matches the current revision
        // exactly, the corpus segment already executed green in this
        // run and is not repeated; the check keeps its own identity
        // and result in the contracts receipt. Any doubt (missing/
        // stale evidence, foreign runId, capture error) runs the
        // focal corpus command below — the mandatory route, unchanged.
        stage("gallery-corpus") {
            sh(
            """
            set -o pipefail
            head=${'$'}(git rev-parse HEAD) || head=''
            tree=${'$'}(tools/pipeline-receipts/tree-key.sh) || tree=''
            run_id=${'$'}(grep -o 'run-[0-9]*-[0-9]*-[0-9a-f]*' target/pipeline-receipts/.contracts-start.tree 2>/dev/null | head -n 1)
            ev=target/pipeline-receipts/.editor-application-tests.status
            ev_ok=0
            if [ -f "${'$'}ev" ]; then
              if [ -n "${'$'}run_id" ] && grep -qx "PASS head=${'$'}head tree=${'$'}tree runId=${'$'}run_id" "${'$'}ev"; then ev_ok=1; fi
              if [ -z "${'$'}run_id" ] && grep -qx "PASS head=${'$'}head tree=${'$'}tree runId=" "${'$'}ev"; then ev_ok=1; fi
            fi
            if [ -n "${'$'}head" ] && [ -n "${'$'}tree" ] && [ "${'$'}ev_ok" = 1 ]; then
              echo "REUSE gallery-corpus: editor-application-tests already executed editor-application:gallery_corpus PASS at head=${'$'}head tree=${'$'}tree runId=${'$'}run_id; focal corpus not repeated (TASK-717)"
            else
              echo "RUN gallery-corpus: no same-revision editor-application evidence (missing, stale, or foreign run); running focal corpus"
              bld rust cargo test -p editor-application --test gallery_corpus --locked || exit 1
            fi
            """
            )
        }

        // TASK-291 (audit 2026-12 H2): the OpenSandbox provider tests are
        // #[ignore]d (code_mode 11 + generators 5 attribute tests; the
        // audit grep count of 12+6 also matched one doc-comment mention
        // in each file) and ran in no gate. They run here with
        // `-- --ignored`, gated by the provider env the tests already
        // read (`TASK189_TEST_OPENSANDBOX_URL`, plus
        // `TASK189_TEST_OPENSANDBOX_API_KEY` for a non-default key; the
        // tests fall back to the documented local server/key when the
        // key var is unset).
        // TASK-625: no test here needs a compiled TS SDK bundle any
        // more (former TASK195_SDK_BUNDLE_DIR branch removed; the
        // data-plan lane runs always-on without a provider).
        // TASK-333: a missing URL no longer exits 0 in silence. The
        // PipelineK DSL has no stage-skip/not-run state and a red
        // stage would block local development, so this stage records
        // its outcome in target/pipeline-receipts/
        // .opensandbox-provider-tests.status (NOT_RUN executed=0
        // notRun=16 / PASS executed=16 notRun=0), prints a NOT_RUN
        // line, and exits 0. The
        // record-contracts-receipt stage below turns that into the
        // receipt: `opensandbox-provider-tests` appears in checks[]
        // only on PASS, and a notRun[] entry (TASK-296 receipt format
        // extension) makes NOT_RUN visible in the receipt and in the
        // pipeline summary line — never a silent green. A set URL
        // with a broken server still fails here (real FAIL, exit 1).
        // The versioned lane that actually executes the 16 tests is
        // scripts/opensandbox-provider-tests.sh (docs/code-mode-
        // opensandbox.md, TASK-333 section).
        stage("opensandbox-provider-tests") {
            sh(
            """
            mkdir -p target/pipeline-receipts
            status_file=target/pipeline-receipts/.opensandbox-provider-tests.status
            if [ -z "${'$'}TASK189_TEST_OPENSANDBOX_URL" ]; then
              echo 'NOT_RUN opensandbox-provider-tests: TASK189_TEST_OPENSANDBOX_URL not set; OpenSandbox provider tests NOT EXECUTED (code_mode 11 + generators 5 = 16; receipt will carry notRun, never a pass; lane: scripts/opensandbox-provider-tests.sh; docs/code-mode-opensandbox.md)'
              printf 'NOT_RUN executed=0 notRun=16\n' > "${'$'}status_file"
            else
              echo 'RUN opensandbox-provider-tests: TASK189_TEST_OPENSANDBOX_URL set; running ignored OpenSandbox provider tests (--ignored)'
              bld rust cargo test -p editor-application --test generators --locked -- --ignored || exit 1
              bld rust cargo test -p editor-application --test code_mode --locked -- --ignored || exit 1
              printf 'PASS executed=16 notRun=0\n' > "${'$'}status_file"
              echo 'PASS opensandbox-provider-tests: 16/16 provider tests executed (generators 5 + code_mode 11)'
            fi
            """
            )
        }

        stage("architecture-fitness") {
            dir("tools/archcheck") {
                sh("bash ../npm-ci-if-stale.sh")
                sh("npm run check")
                sh("npm test")
            }
        }

        // TASK-736 (AC3): affected contracts incorporate the full
        // architecture-fitness family (previously full-only): Cargo
        // dependency graph, globals/thread_local inventory and frontend
        // bridge boundary. Full keeps running the same checks.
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
                sh("bash ../tools/npm-ci-if-stale.sh")
                sh("npx prettier --write src/wasm/*.d.ts")
                sh("npm run lint")
                sh("npm run format:check")
                sh("npx tsc --noEmit")
                sh("npx tsc --noEmit --strict --skipLibCheck --target ES2022 --module ESNext --moduleResolution bundler --esModuleInterop src/vite-env.d.ts tests/helpers/scene-api-fake.ts tests/task17-sceneapi-fake.spec.ts tests/helpers/asset-api-fake.ts tests/helpers/logic-api-fake.ts tests/task18-asset-logic-fake.spec.ts tests/task18-asset-logic-api.spec.ts")
            }
        }

        // TASK-326: contracts receipt, same format and link as the
        // quick receipt (TASK-296, target/pipeline-receipts/
        // quick.json). Written only when reached (every stage above
        // green; PipelineK aborts on failure), keyed by HEAD +
        // working-tree fingerprint. scripts/backlog-close.mjs
        // requires this file AND quick.json valid for the current
        // HEAD+tree before it closes a task.
        // TASK-333: `opensandbox-provider-tests` lands in checks[]
        // only when the provider stage above executed all 16 tests
        // (status file PASS). NOT_RUN/missing status instead
        // land in a notRun[] entry (testsExecuted/testsNotRun), so
        // the receipt never claims the provider tests passed when
        // they did not run — and the SUMMARY line below keeps that
        // distinction in the pipeline output. Existing consumers
        // (backlog-close requiredChecks, spec/suite receipt checks)
        // read checks[] with includes(), so the extended receipt
        // stays compatible; older receipts without notRun[] are
        // read by the inventory as never-executed (TASK-333 AC3).
        // TASK-390/396: fingerprint via tools/pipeline-receipts/tree-key.sh.
        // TASK-402: minted solely via record-receipt.sh — atomic publish
        // (temp + rename, self-validated against the shared contract),
        // strict on fingerprint capture failure, and refused when the
        // tree changed since the .contracts-start.tree stamp captured by
        // spec-inventory (red; no receipt recorded).
        // TASK-694: the stamp is a per-run identity (runId, HEAD inicial,
        // huella, herramienta/target/perfil, origen) claimed against
        // concurrent runs; the receipt carries run{} with both extremes
        // and record-receipt.sh verifies them (plus the claim) before
        // PASS, consuming stamp+claim on publish.
        stage("record-contracts-receipt") {
            sh(
            """
            set -e
            set -o pipefail
            mkdir -p target/pipeline-receipts
            checks='"spec-inventory","ignored-inventory","suite-inventory","test-budget","impact-selection-plan","pipelines-validate","editor-model-tests","workspace-check","clippy-ratchet","editor-application-tests","editor-bevy-tests","gallery-corpus","architecture-fitness","cargo-graph","globals-inventory","frontend-bridge","wasm-build-tool-tests","wasm-artifact","frontend-static-gates"'
            notrun=''
            summary='opensandbox-provider-tests=NOT_RUN (0/16 executed; status file missing)'
            notrun=',"notRun":[{"check":"opensandbox-provider-tests","status":"UNKNOWN","testsExecuted":0,"testsNotRun":16,"reason":"provider status file missing; stage did not record an outcome"}]'
            if [ -f target/pipeline-receipts/.opensandbox-provider-tests.status ]; then
              st=${'$'}(cat target/pipeline-receipts/.opensandbox-provider-tests.status)
              case "${'$'}st" in
                "PASS executed=16 notRun=0")
                  checks="${'$'}checks,\"opensandbox-provider-tests\""
                  notrun=''
                  summary='opensandbox-provider-tests=PASS (16/16 executed)'
                  ;;
                "NOT_RUN executed=0 notRun=16")
                  notrun=',"notRun":[{"check":"opensandbox-provider-tests","status":"NOT_RUN","testsExecuted":0,"testsNotRun":16,"reason":"TASK189_TEST_OPENSANDBOX_URL not set"}]'
                  summary='opensandbox-provider-tests=NOT_RUN (0/16 executed; lane: scripts/opensandbox-provider-tests.sh)'
                  ;;
                *)
                  summary="opensandbox-provider-tests=UNKNOWN (unrecognized status file content: ${'$'}st)"
                  ;;
              esac
            fi
            checks_json="[${'$'}checks]"
            tools/pipeline-receipts/record-receipt.sh target/pipeline-receipts/contracts.json pipelines/gates/contracts.pipeline.kts "${'$'}checks_json" "${'$'}notrun" target/pipeline-receipts/.contracts-start.tree contracts || { echo "ERROR record-contracts-receipt: receipt NOT recorded (see cause above); contracts evidence NOT minted"; exit 1; }
            echo "SUMMARY contracts: ${'$'}summary (full checks in receipt checks[]/notRun[])"
            """
            )
        }
    }
}
