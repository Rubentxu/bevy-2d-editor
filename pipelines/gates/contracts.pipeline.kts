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
        // TASK-296 (audit 2026-12 H7): cross-gate receipt reuse. The
        // quick gate's suite-inventory is a superset of orphans.mjs
        // (same spec-coverage model), so a quick receipt for the exact
        // current HEAD + working-tree fingerprint (target/
        // pipeline-receipts/quick.json, written by quick's final stage
        // only on green) proves both checks for this revision: log an
        // explicit REUSE line and skip. TASK-390: the receipt is
        // validated as parsed JSON with exact head/treeKey/source/
        // checks equality (the previous substring greps accepted
        // forged or stale text naming the right values), and the
        // fingerprint covers untracked content, so missing, stale,
        // incompatible (incl. pre-TASK-390 receipts) or failed
        // evidence always falls through to a full run. Evidence is
        // never reused across revisions or tree states.
        // Fails fast when a Playwright spec is executed by no gate (TASK-183).
        stage("spec-inventory") {
            sh(
            """
            set -e
            set -o pipefail
            head=${'$'}(git rev-parse HEAD)
            tree=${'$'}({ git diff HEAD; git ls-files --others --exclude-standard -z -- ':(exclude)frontend/target' | while IFS= read -r -d '' f; do [ -f "${'$'}f" ] || continue; h=${'$'}(sha256sum < "${'$'}f" | cut -d' ' -f1); printf '%s %s\n' "${'$'}h" "${'$'}f"; done; } | sha256sum | cut -c1-64) || tree=''
            r=target/pipeline-receipts/quick.json
            valid=0
            if [ -n "${'$'}tree" ] && [ -f "${'$'}r" ] && REQ_HEAD="${'$'}head" REQ_TREE="${'$'}tree" node -e '
            const fs = require("fs");
            let r;
            try { r = JSON.parse(fs.readFileSync(process.argv[1], "utf8")); } catch (e) { process.exit(1); }
            const ok = !!r && r.head === process.env.REQ_HEAD && r.treeKey === process.env.REQ_TREE && r.source === "pipelines/ci/quick.pipeline.kts" && Array.isArray(r.checks) && r.checks.includes("inventory");
            process.exit(ok ? 0 : 1);
            ' "${'$'}r"; then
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
        stage("suite-inventory-tool-tests") {
            sh("node --test tools/pipeline-inventory/inventory.test.mjs")
        }

        // TASK-296: same receipt gate as spec-inventory above — the
        // quick run already executed this exact command green for
        // this revision+tree; otherwise run it here in full.
        // TASK-390: same parsed-JSON receipt validation and
        // content-covering fingerprint as spec-inventory.
        stage("suite-inventory") {
            sh(
            """
            set -e
            set -o pipefail
            head=${'$'}(git rev-parse HEAD)
            tree=${'$'}({ git diff HEAD; git ls-files --others --exclude-standard -z -- ':(exclude)frontend/target' | while IFS= read -r -d '' f; do [ -f "${'$'}f" ] || continue; h=${'$'}(sha256sum < "${'$'}f" | cut -d' ' -f1); printf '%s %s\n' "${'$'}h" "${'$'}f"; done; } | sha256sum | cut -c1-64) || tree=''
            r=target/pipeline-receipts/quick.json
            valid=0
            if [ -n "${'$'}tree" ] && [ -f "${'$'}r" ] && REQ_HEAD="${'$'}head" REQ_TREE="${'$'}tree" node -e '
            const fs = require("fs");
            let r;
            try { r = JSON.parse(fs.readFileSync(process.argv[1], "utf8")); } catch (e) { process.exit(1); }
            const ok = !!r && r.head === process.env.REQ_HEAD && r.treeKey === process.env.REQ_TREE && r.source === "pipelines/ci/quick.pipeline.kts" && Array.isArray(r.checks) && r.checks.includes("inventory");
            process.exit(ok ? 0 : 1);
            ' "${'$'}r"; then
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
        stage("editor-model-tests") {
            sh("bld rust cargo test -p editor-model --locked")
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
            if pkg-config --modversion alsa >/dev/null 2>&1; then
              echo "alsa: pkg-config finds alsa, no shim needed"
            else
              SHIM=${'$'}(mktemp -d)
              trap 'rm -rf "${'$'}SHIM"' EXIT
              LIB=""
              for d in /usr/lib64 /usr/lib /lib64 /lib; do
                if [ -e "${'$'}d/libasound.so.2" ]; then LIB="${'$'}d/libasound.so.2"; break; fi
              done
              if [ -n "${'$'}LIB" ]; then
                ln -s "${'$'}LIB" "${'$'}SHIM/libasound.so"
                printf 'prefix=/usr\nexec_prefix=${'$'}{prefix}\nlibdir=%s\nincludedir=${'$'}{prefix}/include\n\nName: alsa\nDescription: shim for bevy tests (runtime lib present, -dev absent)\nVersion: 1.2.0\nLibs: -L${'$'}{libdir} -lasound\nCflags: -I${'$'}{includedir}\n' "${'$'}SHIM" > "${'$'}SHIM/alsa.pc"
                export PKG_CONFIG_PATH="${'$'}SHIM${'$'}{PKG_CONFIG_PATH:+:${'$'}PKG_CONFIG_PATH}"
                echo "alsa shim created: PKG_CONFIG_PATH=${'$'}SHIM (libasound.so -> ${'$'}LIB)"
              else
                echo "WARN alsa: alsa.pc missing and no libasound.so.2 found in /usr/lib64 /usr/lib /lib64 /lib; alsa-sys will fail with the real error"
              fi
            fi
            bld rust cargo check --workspace --all-targets --locked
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
            if pkg-config --modversion alsa >/dev/null 2>&1; then
              echo "alsa: pkg-config finds alsa, no shim needed"
            else
              SHIM=${'$'}(mktemp -d)
              trap 'rm -rf "${'$'}SHIM"' EXIT
              LIB=""
              for d in /usr/lib64 /usr/lib /lib64 /lib; do
                if [ -e "${'$'}d/libasound.so.2" ]; then LIB="${'$'}d/libasound.so.2"; break; fi
              done
              if [ -n "${'$'}LIB" ]; then
                ln -s "${'$'}LIB" "${'$'}SHIM/libasound.so"
                printf 'prefix=/usr\nexec_prefix=${'$'}{prefix}\nlibdir=%s\nincludedir=${'$'}{prefix}/include\n\nName: alsa\nDescription: shim for bevy tests (runtime lib present, -dev absent)\nVersion: 1.2.0\nLibs: -L${'$'}{libdir} -lasound\nCflags: -I${'$'}{includedir}\n' "${'$'}SHIM" > "${'$'}SHIM/alsa.pc"
                export PKG_CONFIG_PATH="${'$'}SHIM${'$'}{PKG_CONFIG_PATH:+:${'$'}PKG_CONFIG_PATH}"
                echo "alsa shim created: PKG_CONFIG_PATH=${'$'}SHIM (libasound.so -> ${'$'}LIB)"
              else
                echo "WARN alsa: alsa.pc missing and no libasound.so.2 found in /usr/lib64 /usr/lib /lib64 /lib; alsa-sys will fail with the real error"
              fi
            fi
            bld rust cargo build -p editor-bevy --locked || exit 1
            bld rust cargo test -p editor-application --locked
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
            if pkg-config --modversion alsa >/dev/null 2>&1; then
              echo "alsa: pkg-config finds alsa, no shim needed"
            else
              SHIM=${'$'}(mktemp -d)
              trap 'rm -rf "${'$'}SHIM"' EXIT
              LIB=""
              for d in /usr/lib64 /usr/lib /lib64 /lib; do
                if [ -e "${'$'}d/libasound.so.2" ]; then LIB="${'$'}d/libasound.so.2"; break; fi
              done
              if [ -n "${'$'}LIB" ]; then
                ln -s "${'$'}LIB" "${'$'}SHIM/libasound.so"
                printf 'prefix=/usr\nexec_prefix=${'$'}{prefix}\nlibdir=%s\nincludedir=${'$'}{prefix}/include\n\nName: alsa\nDescription: shim for bevy tests (runtime lib present, -dev absent)\nVersion: 1.2.0\nLibs: -L${'$'}{libdir} -lasound\nCflags: -I${'$'}{includedir}\n' "${'$'}SHIM" > "${'$'}SHIM/alsa.pc"
                export PKG_CONFIG_PATH="${'$'}SHIM${'$'}{PKG_CONFIG_PATH:+:${'$'}PKG_CONFIG_PATH}"
                echo "alsa shim created: PKG_CONFIG_PATH=${'$'}SHIM (libasound.so -> ${'$'}LIB)"
              else
                echo "WARN alsa: alsa.pc missing and no libasound.so.2 found in /usr/lib64 /usr/lib /lib64 /lib; alsa-sys will fail with the real error"
              fi
            fi
            bld rust cargo test -p editor-bevy --locked
            """
            )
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
        // key var is unset). The one code_mode test that additionally
        // needs TASK195_SDK_BUNDLE_DIR is skipped visibly (libtest
        // --skip) when only the URL is set.
        // TASK-333: a missing URL no longer exits 0 in silence. The
        // PipelineK DSL has no stage-skip/not-run state and a red
        // stage would block local development, so this stage records
        // its outcome in target/pipeline-receipts/
        // .opensandbox-provider-tests.status (NOT_RUN executed=0
        // notRun=16 / PARTIAL executed=15 notRun=1 / PASS executed=16
        // notRun=0), prints a NOT_RUN line, and exits 0. The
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
              if [ -n "${'$'}TASK195_SDK_BUNDLE_DIR" ]; then
                bld rust cargo test -p editor-application --test code_mode --locked -- --ignored || exit 1
                printf 'PASS executed=16 notRun=0\n' > "${'$'}status_file"
                echo 'PASS opensandbox-provider-tests: 16/16 provider tests executed (generators 5 + code_mode 11)'
              else
                echo 'NOT_RUN opensandbox-sdk-bundle: TASK195_SDK_BUNDLE_DIR not set; sdk_bundle_program_runs_inside_sandbox NOT EXECUTED (1 of 16; every other provider test runs; receipt will carry PARTIAL notRun)'
                bld rust cargo test -p editor-application --test code_mode --locked -- --ignored --skip sdk_bundle_program_runs_inside_sandbox || exit 1
                printf 'PARTIAL executed=15 notRun=1\n' > "${'$'}status_file"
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

        // TASK-326: contracts receipt, same format and link as the
        // quick receipt (TASK-296, target/pipeline-receipts/
        // quick.json). Written only when reached (every stage above
        // green; PipelineK aborts on failure), keyed by HEAD +
        // working-tree fingerprint. scripts/backlog-close.mjs
        // requires this file AND quick.json valid for the current
        // HEAD+tree before it closes a task.
        // TASK-333: `opensandbox-provider-tests` lands in checks[]
        // only when the provider stage above executed all 16 tests
        // (status file PASS). NOT_RUN/PARTIAL/missing status instead
        // land in a notRun[] entry (testsExecuted/testsNotRun), so
        // the receipt never claims the provider tests passed when
        // they did not run — and the SUMMARY line below keeps that
        // distinction in the pipeline output. Existing consumers
        // (backlog-close requiredChecks, spec/suite receipt checks)
        // read checks[] with includes(), so the extended receipt
        // stays compatible; older receipts without notRun[] are
        // read by the inventory as never-executed (TASK-333 AC3).
        // TASK-390: fingerprint now covers untracked content (same
        // formula as quick's receipt stage).
        stage("record-contracts-receipt") {
            sh(
            """
            set -e
            set -o pipefail
            mkdir -p target/pipeline-receipts
            head=${'$'}(git rev-parse HEAD)
            tree=${'$'}({ git diff HEAD; git ls-files --others --exclude-standard -z -- ':(exclude)frontend/target' | while IFS= read -r -d '' f; do [ -f "${'$'}f" ] || continue; h=${'$'}(sha256sum < "${'$'}f" | cut -d' ' -f1); printf '%s %s\n' "${'$'}h" "${'$'}f"; done; } | sha256sum | cut -c1-64) || { echo "ERROR record-contracts-receipt: cannot compute tree fingerprint; receipt NOT recorded"; exit 1; }
            checks='"spec-inventory","suite-inventory","test-budget","impact-selection-plan","pipelines-validate","editor-model-tests","workspace-check","editor-application-tests","editor-bevy-tests","gallery-corpus","architecture-fitness","wasm-build-tool-tests","wasm-artifact","frontend-static-gates"'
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
                "PARTIAL executed=15 notRun=1")
                  notrun=',"notRun":[{"check":"opensandbox-provider-tests","status":"PARTIAL","testsExecuted":15,"testsNotRun":1,"notRunTests":["sdk_bundle_program_runs_inside_sandbox"],"reason":"TASK195_SDK_BUNDLE_DIR not set"}]'
                  summary='opensandbox-provider-tests=PARTIAL (15/16 executed; sdk_bundle_program_runs_inside_sandbox NOT_RUN)'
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
            printf '{"head":"%s","treeKey":"%s","checks":[%s]%s,"source":"pipelines/gates/contracts.pipeline.kts"}\n' "${'$'}head" "${'$'}tree" "${'$'}checks" "${'$'}notrun" > target/pipeline-receipts/contracts.json
            echo "RECEIPT contracts recorded: target/pipeline-receipts/contracts.json head=${'$'}head tree=${'$'}tree"
            echo "SUMMARY contracts: ${'$'}summary (full checks in receipt checks[]/notRun[])"
            """
            )
        }
    }
}
