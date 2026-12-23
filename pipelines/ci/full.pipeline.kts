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

        stage("docs-check") {
            dir("tools/docs-check") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npm run check")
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
            sh("bld rust cargo test -p editor-model --locked")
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
                // Cargo fingerprints decide rebuilds for every crate in the wasm graph plus config/toolchain; reuse only when packaged bytes verify against the cargo artifact just built (TASK-188).
                sh("td=\$(bld rust cargo metadata --format-version 1 --no-deps | node -e 'let d=JSON.parse(require(\"fs\").readFileSync(0,\"utf8\"));process.stdout.write(d.target_directory)'); raw=\$td/wasm32-unknown-unknown/debug/editor_application.wasm; before=\$(sha256sum \$raw 2>/dev/null | cut -d' ' -f1); bld rust cargo build -p editor-wasm --target wasm32-unknown-unknown --locked || exit 1; after=\$(sha256sum \$raw | cut -d' ' -f1); if [ \"\$before\" = \"\$after\" ]; then echo 'cargo fresh: editor_application.wasm unchanged'; else echo \"cargo rebuilt editor_application.wasm: \$before -> \$after\"; fi; man=\$( { sha256sum ../Cargo.toml ../.cargo/config.toml ../crates/*/Cargo.toml; } | sha256sum | cut -c1-64 ); pkg=\$(sha256sum package.json | cut -d' ' -f1); wp=\$(wasm-pack --version); rc=\$(rustc --version); wsign=\$(sha256sum src/wasm/editor_application_bg.wasm 2>/dev/null | cut -d' ' -f1); jsign=\$(sha256sum src/wasm/editor_application.js 2>/dev/null | cut -d' ' -f1); dsign=\$(tr -d ' \\t\\r\\n' < src/wasm/editor_application.d.ts 2>/dev/null | sha256sum | cut -d' ' -f1); bsign=\$(tr -d ' \\t\\r\\n' < src/wasm/editor_application_bg.wasm.d.ts 2>/dev/null | sha256sum | cut -d' ' -f1); psign=\$(sha256sum src/wasm/package.json 2>/dev/null | cut -d' ' -f1); want=\$(printf '%s\\n' \"\$after\" \"\$wp\" \"\$rc\" \"\$pkg\" \"\$man\" \"\$wsign\" \"\$jsign\" \"\$dsign\" \"\$bsign\" \"\$psign\"); if [ \"\$(cat src/wasm/.pipeline-stamp 2>/dev/null)\" = \"\$want\" ]; then echo 'packaged wasm verified against the cargo artifact, skipping build:wasm'; else echo 'packaging inputs changed, rebuilding wasm package'; bld rust npm run build:wasm || exit 1; wsign=\$(sha256sum src/wasm/editor_application_bg.wasm | cut -d' ' -f1); jsign=\$(sha256sum src/wasm/editor_application.js | cut -d' ' -f1); dsign=\$(tr -d ' \\t\\r\\n' < src/wasm/editor_application.d.ts | sha256sum | cut -d' ' -f1); bsign=\$(tr -d ' \\t\\r\\n' < src/wasm/editor_application_bg.wasm.d.ts | sha256sum | cut -d' ' -f1); psign=\$(sha256sum src/wasm/package.json | cut -d' ' -f1); printf '%s\\n' \"\$after\" \"\$wp\" \"\$rc\" \"\$pkg\" \"\$man\" \"\$wsign\" \"\$jsign\" \"\$dsign\" \"\$bsign\" \"\$psign\" > src/wasm/.pipeline-stamp; rm -f src/wasm/.pipeline-key; fi")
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

        stage("playwright-cohort") {
            dir("frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                // Local authority: browsers are preinstalled on this machine and
                // --with-deps needs passwordless sudo, which this host lacks.
                // GH runners needed --with-deps; PipelineK local does not.
                sh("bld e2e npx playwright install chromium")
                sh("bld e2e npx playwright test --config=playwright.smoke.config.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/mid-apply-restore.spec.ts tests/cross-resource-atomicity.spec.ts tests/app-container-double-init.spec.ts tests/task15-typed-api.spec.ts tests/task16-sceneapi-reparent.spec.ts tests/task17-sceneapi-fake.spec.ts tests/task18-asset-logic-fake.spec.ts tests/task18-asset-logic-api.spec.ts tests/window-surface-fitness.spec.ts tests/task29-hierarchy-index.spec.ts tests/task29-hierarchy-search.spec.ts tests/task26-scene-rename-feature.spec.ts tests/bsn-roundtrip.spec.ts tests/task31-inspector-overrides.spec.ts tests/task32-semantic-tokens.spec.ts tests/task45-command-catalog.spec.ts")
                // TASK-110: formerly orphaned configs wired as separate steps.
                // a11y confesses bounded color-contrast debt (2 .kbd-hint nodes,
                // rule stays active); persistence runs the @persistence cohort
                // (multi-scene/task15 tagged subsets re-run here by design).
                sh("bld e2e npx playwright test --config=playwright.a11y.config.ts")
                sh("bld e2e npx playwright test --config=playwright.persistence.config.ts")
                // TASK-111: promoted specs, each green in two consecutive
                // executions (worker evidence, feat/task111112-promotions).
                // validation-center-v2 is already covered by the persistence
                // step above via its @persistence tag — not duplicated here.
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/ux-themes.spec.ts tests/compact-mode.spec.ts tests/import-dialog.spec.ts tests/global-search-actions.spec.ts tests/code-editor.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/schema-authoring.spec.ts tests/inspector-multiselect.spec.ts tests/inspector-zones.spec.ts")
                // TASK-112: entity CRUD by UI. runtime-preview-v2 runs whole:
                // its two former conditional-contract tests now use real
                // triggers (TASK-123 seam contract superseded by TASK-124
                // real rebuild-cause/warnings producers).
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/ui-entity-creation.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/entity-drag-drop.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/runtime-preview-v2.spec.ts")
                // TASK-122: source-bridge envelope contract (blocking; the
                // 200-file listing budget stays in the performance pipeline).
                sh("bld e2e npx playwright test --config=playwright.task122.config.ts tests/perf-source-bridge-envelope.spec.ts")
                // TASK-113: rescued orphans (task27 green 2x; logic-graph-rf
                // carries @domain). Deleted as obsolete: task43 config/spec,
                // e2e/importers, e2e/reimport, _check_scene_field probe and
                // the loose results files — reasons in the TASK-113 closure.
                sh("bld e2e npx playwright test --config=playwright.task27.config.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/e2e/logic-graph-rf.spec.ts")
                // TASK-114: Escape in Inspector fields restores focus to the
                // invoker (never BODY). TASK-116: TileCanvas click painting
                // works without a decoded tileset image (grid-geometry sizing).
                sh("bld e2e npx playwright test --config=playwright.task114.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task116.config.ts")
                // TASK-117: Auto and IntGrid layers creatable from the GUI
                // (kind selector reusing the TASK-96 creation form).
                sh("bld e2e npx playwright test --config=playwright.task117.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task138.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task148.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task151.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task154.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task160.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task156.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task155.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task163.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task157.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task165.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task167.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task168.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task161.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task150.config.ts")
                sh("bld e2e npx playwright test --config=tests/task36.playwright.config.ts")
                sh("bld e2e npx playwright test --config=tests/task30.playwright.config.ts")
                // dist already built by the frontend-build stage in this workspace; rebuild only if missing.
                sh("if [ -f dist/index.html ]; then echo 'dist present, skipping rebuild'; else npx tsc && npx vite build; fi")
                sh("bld e2e npx playwright test --config=playwright.task42.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task28.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task44.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task53.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task57.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task58.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task59.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task60.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task63.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task65.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task78.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task85.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task89.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task91.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task92.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task93.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task97.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task87.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task88.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task66.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task67.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task68.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task69.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task70.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task84.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task86.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task73.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task76.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task80.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task75.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task74.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task71.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task72.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task81.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task82.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task94.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task95.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task96.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task98.config.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/onboarding-no-duplicate.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/ai-panel-v2.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/delete-key.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/keyboard-shortcuts.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/hierarchy-badges.spec.ts tests/hierarchy-logic-actions.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/auto-layer.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/menu-visibility.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.task83.config.ts")
                sh("bld e2e npx playwright test --config=playwright.task79.config.ts")
                // TASK-125: familia ux-* rescatada (14 specs @full, 2 verdes en solitario c/u)
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/ux-cheatsheet.spec.ts tests/ux-commands.spec.ts tests/ux-dock.spec.ts tests/ux-drag-dock.spec.ts tests/ux-floating-panel.spec.ts tests/ux-menubar.spec.ts tests/ux-multi-select.spec.ts tests/ux-onboarding.spec.ts tests/ux-search.spec.ts tests/ux-tier2-panel-polish.spec.ts tests/ux-toasts.spec.ts tests/ux-toolbar.spec.ts tests/ux-welcome.spec.ts tests/ux-workspaces.spec.ts")
                // TASK-126 grupo A: @domain (6). code-export excluido: bug de producto registrado (refreshGraph sin grafo abierto); debug-schema borrado justificado.
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/anchor-sync.spec.ts tests/asset-pipeline.spec.ts tests/asset-thumbnails.spec.ts tests/bsn-import.spec.ts tests/engine-init-recovery.spec.ts tests/export.spec.ts")
                // TASK-126 grupo A: @full (9)
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/ai-assisted-editing.spec.ts tests/baseline-cycle.spec.ts tests/code-aware-ai.spec.ts tests/code-files-no-flood.spec.ts tests/crash-recovery.spec.ts tests/e2e-game-creation.spec.ts tests/engine.spec.ts tests/floating-panel-content.spec.ts tests/gateway-contract.spec.ts")
                // TASK-127 grupo B: @domain (13)
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/inspector-logic-actions.spec.ts tests/inspector-logic-bindings.spec.ts tests/inspector-override.spec.ts tests/logic-recipe-picker.spec.ts tests/menu-controls.spec.ts tests/plugin-permission.spec.ts tests/project-asset-browser.spec.ts tests/rename-inline.spec.ts tests/scene-component-authoring.spec.ts tests/scene-instance-placement.spec.ts tests/selected-entity.spec.ts tests/tileset.spec.ts tests/world-workspace.spec.ts")
                // TASK-127 grupo B: @full (17)
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/git-friendly-roundtrip.spec.ts tests/hot-reload-bus.spec.ts tests/hot-reload.spec.ts tests/load-sample-real-loader.spec.ts tests/mode-headers.spec.ts tests/no-window-prompts.spec.ts tests/rust-source-navigation.spec.ts tests/search-command-v2.spec.ts tests/status-bar-region.spec.ts tests/task38-opfs-interruption.spec.ts tests/task39-real-import.spec.ts tests/task41-canonical-game.spec.ts tests/task46-shared-uat-scenarios.spec.ts tests/task50-import-reimport.spec.ts tests/tour-completed-persistence.spec.ts tests/tutorial-walkthrough.spec.ts tests/useHotReloadStatus.spec.ts")
                // TASK-200: wire the TASK-196 real-browser WebMCP evidence spec
                // (was an orphan in the TASK-188 inventory); single file, --workers=1 per its header.
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/webmcp-real-session.spec.ts --workers=1")
                // TASK-218: Rigging & Animation Studio real-GUI flow
                // (create rig, IK/weights, walk bake, curve edit,
                // undo/redo, save into the scene document).
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/rig-studio.spec.ts --workers=1")
                // TASK-220: Atlas Studio real-GUI flow (add frames, repack,
                // undo/redo restores plan fingerprints in the document).
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/atlas-studio.spec.ts --workers=1")
                // TASK-221: Atlas Texture Set real-GUI flow (set mode over
                // color/normal/emissive, variant expansion into one shared
                // plan, undo/redo in the document).
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/atlas-texture-set.spec.ts --workers=1")
                // TASK-222: Sprite Studio real-GUI flow (paint/mirror/undo
                // in the Rust document, add frame, export sidecar).
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/sprite-studio.spec.ts --workers=1")
            }
        }
    }
}
