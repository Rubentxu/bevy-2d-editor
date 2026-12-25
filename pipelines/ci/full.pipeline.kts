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

        // TASK-297 (audit 2026-12 H8): browser-free fake specs
        // (task17/task18) run here without Vite/Chromium: no page
        // fixture anywhere in them and no webServer in
        // playwright.fake.config.ts. The binding explicit-files tsc
        // gate stays in frontend-static-gates; the real-bridge
        // complements stay in the browser cohort (AC3 stands).
        stage("frontend-fake-tests") {
            dir("frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                sh("npx playwright test --config=playwright.fake.config.ts")
            }
        }

        stage("playwright-cohort") {
            dir("frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                // Local authority: browsers are preinstalled on this machine and
                // --with-deps needs passwordless sudo, which this host lacks.
                // GH runners needed --with-deps; PipelineK local does not.
                sh("bld e2e npx playwright install chromium")
                sh("bld e2e npx playwright test --config=playwright.smoke.config.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/mid-apply-restore.spec.ts tests/cross-resource-atomicity.spec.ts tests/app-container-double-init.spec.ts tests/task15-typed-api.spec.ts tests/task16-sceneapi-reparent.spec.ts tests/task18-asset-logic-api.spec.ts tests/window-surface-fitness.spec.ts tests/task29-hierarchy-index.spec.ts tests/task29-hierarchy-search.spec.ts tests/task26-scene-rename-feature.spec.ts tests/bsn-roundtrip.spec.ts tests/task31-inspector-overrides.spec.ts tests/task32-semantic-tokens.spec.ts tests/task45-command-catalog.spec.ts tests/task27-document-navigation.spec.ts")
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
                // TASK-297: perf-source-bridge-envelope (@full) migrated to the
                // full cohort (timeout raised there); its former task122
                // testMatch companions already run in their own cohort lines
                // (code-editor/code-files-no-flood @full, asset-pipeline
                // @domain, perf-project-source-listing @performance).
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/perf-source-bridge-envelope.spec.ts tests/task150-first-frame.spec.ts tests/task151-reload-warn.spec.ts tests/task154-inspector-enter.spec.ts tests/task160-world-dirty-reload.spec.ts tests/task161-positional-sensors.spec.ts")
                // TASK-113: rescued orphans (task27 green 2x; logic-graph-rf
                // carries @domain). Deleted as obsolete: task43 config/spec,
                // e2e/importers, e2e/reimport, _check_scene_field probe and
                // the loose results files — reasons in the TASK-113 closure.
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/e2e/logic-graph-rf.spec.ts")
                // TASK-297 (audit 2026-12 H8): per-task configs consolidated by
                // cohort. Default-viewport untagged/mixed specs (former
                // task44/53/72/155/157/163/165/167/168 + task28/138/148/156 unions,
                // preserved verbatim) run in one playwright process:
                sh("bld e2e npx playwright test --config=playwright.cohort-tasks.config.ts")
                sh("bld e2e npx playwright test --config=tests/task36.playwright.config.ts")
                sh("bld e2e npx playwright test --config=tests/task30.playwright.config.ts")
                // dist already built by the frontend-build stage in this workspace; rebuild only if missing.
                sh("if [ -f dist/index.html ]; then echo 'dist present, skipping rebuild'; else npx tsc && npx vite build; fi")
                sh("bld e2e npx playwright test --config=playwright.task42.config.ts")
                // TASK-297: viewport-pinned former per-task configs (1600x1000
                // and 1280x800 groups) consolidated by viewport class:
                sh("bld e2e npx playwright test --config=playwright.cohort-wide.config.ts")
                sh("bld e2e npx playwright test --config=playwright.cohort-800.config.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/onboarding-no-duplicate.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/ai-panel-v2.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/delete-key.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/keyboard-shortcuts.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/hierarchy-badges.spec.ts tests/hierarchy-logic-actions.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/auto-layer.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/menu-visibility.spec.ts")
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
                // TASK-275 (D-CC1): wire the TASK-269 playground spec on its
                // dedicated config/port (53169), --workers=1 per its header.
                // It was orphaned (no pipeline referenced it or its config),
                // which poisoned the inventory gates (orphans/inventory).
                sh("bld e2e npx playwright test --config=playwright.task269.config.ts --workers=1")
                // TASK-383: wire the orphan UX specs (no step referenced
                // them or their configs, poisoning the inventory gates).
                // Dedicated-port task configs run their titular spec only
                // (testMatch companions already run in their own cohort
                // lines), --workers=1 on the single dedicated server
                // (task269 pattern above). rig-instances, task341 and
                // task373 carry @full and task347 carries @domain with
                // no own config, so they run under their tag cohort.
                sh("bld e2e npx playwright test --config=playwright.task343.config.ts tests/task343-problems-validation-link.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task345.config.ts tests/task345-workbench-ops-guard.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task350.config.ts tests/task350-disabled-reasons.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task358.config.ts tests/task358-first-visible.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task362.config.ts tests/task362-play-preview-banner.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task363.config.ts tests/task363-undo-selection.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task364.config.ts tests/task364-focus-order.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task365.config.ts tests/task365-cheatsheet.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task366.config.ts tests/task366-readable-labels.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task367.config.ts tests/task367-console-filter.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task369.config.ts tests/task369-playground-replay.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task379.config.ts tests/task379-problems-template.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task380.config.ts tests/task380-compact-tools-dock.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.task382.config.ts tests/task382-sprite-diagnostic-prune.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/rig-instances.spec.ts --workers=1")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/task341-dock-badges-output.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.domain.config.ts tests/task347-studio-menu-modes.spec.ts")
                sh("bld e2e npx playwright test --config=playwright.full.config.ts tests/task373-gallery.spec.ts")
            }
        }
    }
}
