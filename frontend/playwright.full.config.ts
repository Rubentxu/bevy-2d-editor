import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * Full cohort — the complete browser suite in ONE Playwright process
 * (TASK-335; formerly ~30 invocations of this config plus the cohort
 * and per-task configs absorbed below).
 *
 * Projects (disjoint file lists, except the six files whose duplicate
 * execution across the former cohort-tasks and full lines is preserved
 * on purpose):
 * - `chromium`: the @full-tagged specs (plus code-export, absorbed
 *   by TASK-480 after its TASK-126 exclusion was revalidated). No tag
 *   filter is needed here:
 *   the TASK-335 --list sweep proved every test in these files already
 *   ran under the former tag filter (zero excluded tests), so running
 *   the files whole is the same test set. The project keeps the name
 *   `chromium` because committed screenshot baselines embed it
 *   (keyboard-shortcuts).
 * - `serial`: specs formerly launched with a single worker
 *   (webmcp-real-session, rig/atlas/sprite studios, rig-instances);
 *   the project worker limit preserves that serialization.
 *   TASK-468 adds the @full-tagged task452 focal spec here.
 *   TASK-758 adds the untagged task758-studio-window focal spec here
 *   (full-window studio route; serialized next to the rig/atlas/sprite
 *   studio specs it exercises). TASK-764 adds the untagged
 *   task764-atlas-window focal spec here (Atlas Studio full-window
 *   review; serialized next to the atlas studio specs it exercises).
 *   TASK-763 adds the untagged task763-sprite-studio-window focal spec
 *   here (full-window Sprite Studio; serialized next to sprite-studio).
 *   TASK-774 adds the untagged task774-illumination-studio focal spec here
 *   (full-window Iluminación studio; serialized next to the studio specs).
 *   TASK-765 adds the untagged task765-sprite-to-atlas focal spec here
 *   (Sprite Studio → Atlas provenance transfer; serialized next to
 *   atlas-studio and sprite-studio). TASK-766 adds
 *   task766-atlas-set-delivery next to it (coherent texture-set
 *   delivery: pre-write review and effective destination per sheet).
 *   TASK-776 adds the untagged task776-sound-studio-window focal spec
 *   here (full-window Sound Studio; serialized next to the studio specs).
 *   TASK-760 adds the untagged task760-rig-scope focal spec here
 *   (rig scope banner across two instances; serialized next to the
 *   rig studio specs it exercises).
 *   TASK-759 adds the untagged task759-studio-layout focal spec here
 *   (per-studio disposition/focus recovery; serialized next to the
 *   studio specs it exercises).
 *   TASK-761 adds the untagged task761-rig-animation-tracks focal
 *   spec here (animation tracks & poses window over the active
 *   clip; serialized next to the rig studio specs it exercises).
 *   TASK-762 adds the untagged task762-rig-rotation-key focal
 *   spec here (keyboard selection of chest rotation key 3 by
 *   identity in the tracks window; serialized next to the rig
 *   studio specs it exercises).
 *   TASK-767 adds the untagged task767-sprite-clips focal spec here
 *   (Sprite2D clip editing from the Inspector, separated from the
 *   skeleton tracks; serialized next to the rig studio specs).
 *   TASK-772 adds the untagged task772-physics-studio focal spec here
 *   (Colisiones full-window trace/drag/undo; serialized next to the
 *   studio specs it exercises).
 *   TASK-780 adds the untagged task780-logic-graph-fullscreen focal
 *   spec here (full-screen logic graph round trip from an actor +
 *   degraded-bridge preservation; serialized next to the studio
 *   specs it exercises GUI state beside).
 *   TASK-785 adds the untagged task785-character-recipe focal spec here
 *   (Gallery recipe preview/generate into Rigging with origin identity;
 *   serialized next to the studio specs it exercises).
 *   TASK-783 adds the untagged task783-scene-return focal spec here
 *   (selection/transforms/camera survive the studio round-trip;
 *   serialized next to the studio specs it exercises).
 *   TASK-788 adds the untagged task788-play-tick-inspection focal spec
 *   here (per-tick Play inspection: pause/step/land, Stop restores
 *   authoring state, second run clean; serialized next to the studio
 *   specs it exercises).
 *   TASK-791 adds the untagged task791-build-track focal spec here
 *   (Entrega tracked by operation id: opening facts, pending host
 *   request, stale refusal, previous preserved, native plan parity).
 *   TASK-792 adds the untagged task792-gravedad-edit focal spec here
 *   (GUI Inspector edit of gravedad nivel-1 pickup_1 x -180 -> -172,
 *   Ctrl+S, backup export read back; serialized next to the studio
 *   specs it exercises; its playwright.task792.config.ts remains the
 *   focal launcher on own port 53792).
 *   TASK-790 adds the untagged task790-studio-cost focal spec here
 *   (Diagnóstico unit/interval/origin rows, 30 studio alternations
 *   with p50/p95 cost artifact, zero residual after close and
 *   hidden-view sampling pause; serialized next to the studio specs
 *   it exercises).
 *   TASK-775 adds the untagged task775-sprite-material-compare focal
 *   spec to the `wide` project below instead (its TASK-58 pixel
 *   probes need the pinned 1600x1000 canvas; Scene-vs-Player
 *   Flash/Dissolve comparison at one shared instant from the
 *   Inspector; serialized params by GUI and Rust routes;
 *   two-instant pixel accreditation; selection recovery; missing
 *   texture names resource + destinations).
 *   TASK-777 adds the untagged task777-localization-hud focal spec
 *   here (dedicated HUD localization window: key tree/search,
 *   parallel languages, pseudo HUD estimate vs real, Volver preserves
 *   key/screen, PO batch roundtrip; serialized next to the studio
 *   specs it exercises).
 *   TASK-778 adds the untagged task778-screen-flow-window focal spec
 *   here (menu/pause flow studio: graph selection, valid transition
 *   edit, save/reopen roundtrip, broken-link save gate, keyboard
 *   preview; serialized next to the studio specs).
 *   TASK-781 adds the untagged task781-code-editor-return focal spec
 *   here (file/draft/cursor kept across tool-change cancel, save-and-
 *   return recovery, external-conflict and write-failure focus).
 *   TASK-787 adds the untagged task787-diagnostic-navigation focal
 *   spec here (diagnostic → resource by reference and back, doctor
 *   identity parity fields, scoped fix retirement without
 *   resurrection, copiable unresolvable diagnostic).
 *   TASK-808 adds the untagged task808-provenance focal spec here
 *   (Gallery generated-result provenance chain by identity; opening
 *   the source is read-only and the persisted rig state stays
 *   deep-equal; serialized next to the studio specs it exercises;
 *   its playwright.task808.config.ts remains the focal launcher on
 *   own port 53808).
 * - `tasks`: the former cohort-tasks default-viewport untagged specs
 *   plus the two TASK-340 specs (formerly orphaned: no pipeline line
 *   referenced them or their config). TASK-449 adds the untagged
 *   task442/task444/task446/task448 focal specs here. TASK-468 adds
 *   the untagged task451/task453/task454/task455/task456/task457/
 *   task458/task459/task464/task467 focal specs here. TASK-478 adds
 *   the untagged task472/task474 focal specs here. TASK-489 adds
 *   the untagged task483/task485/task486/task488 focal specs (R9+R10
 *   wave) here; their playwright.taskXXX.config.ts remain focal
 *   launchers on own ports. TASK-554 adds the untagged
 *   task537/task538/task539/task541/task542/task543/task545/task546/
 *   task551/task552/task553 focal specs (UX wave) here the same way.
 *   TASK-574 adds the untagged R15 LUMI focal specs
 *   task556/task557/task559/task561/task562/task568/task570/task571/
 *   task573 here the same way (their `@full` header lines are
 *   comments, not Playwright tags — TASK-478 tag model); their
 *   playwright.taskXXX.config.ts remain focal launchers on own
 *   ports. task565/task567 hardcode their own vite origins, so they
 *   run as titular dedicated steps in full.pipeline.kts instead.
 * - `dedicated`: the TASK-383 titular specs formerly run one by one
 *   on dedicated ports with a single worker (task269 pattern), plus
 *   task269-playground itself. Their dedicated ports existed for
 *   concurrent worktree isolation; this gate runs sequentially on the
 *   shared 5173 server (TASK-297 rationale), and no spec hardcodes a
 *   port (ports appear only in header comments). TASK-449 adds the
 *   task428/task438 single-worker probe pair here.
 * - `wide` / `w800`: the former cohort-wide (1600x1000) and
 *   cohort-800 (1280x800) viewport-pinned groups, deviceScaleFactor 1.
 * - `task42`: production-profile first-contact spec(s) against the
 *   built bundle via vite preview on 5221 (third web server below;
 *   the pipeline builds dist first), timeout kept at its 180_000.
 *
 * TASK-478: each file is declared in its project's testMatch below
 * (the six intentional cross-project duplicates stay declared in
 * both projects); the static inventory derives the cohort union
 * from the projects (spec-coverage.mjs configProjects). There is
 * no top-level list to keep in sync, and the --list discovery
 * contrast (playwright-discovery.mjs, Full gate) verifies that
 * Playwright discovers every declared pair.
 */

export default definePlaywrightConfig({
  // TASK-297: raised from 120_000 so tagged specs migrated from
  // per-task configs with longer timeouts keep their budget.
  timeout: 600_000,
  use: { baseURL: "http://localhost:5173", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    "shared",
    // TASK-42 production profile: serve the built bundle, never dev.
    { previewPort: 5221 },
  ],
  projects: [
    {
      name: "chromium",
      testMatch: [
        "ai-assisted-editing.spec.ts",
        "ai-panel-v2.spec.ts",
        "baseline-cycle.spec.ts",
        "code-aware-ai.spec.ts",
        "code-editor.spec.ts",
        "code-export.spec.ts",
        "code-files-no-flood.spec.ts",
        "compact-mode.spec.ts",
        "crash-recovery.spec.ts",
        "e2e-game-creation.spec.ts",
        "engine.spec.ts",
        "floating-panel-content.spec.ts",
        "gateway-contract.spec.ts",
        "git-friendly-roundtrip.spec.ts",
        "global-search-actions.spec.ts",
        "hot-reload-bus.spec.ts",
        "hot-reload.spec.ts",
        "import-dialog.spec.ts",
        "keyboard-shortcuts.spec.ts",
        "load-sample-real-loader.spec.ts",
        "menu-visibility.spec.ts",
        "mode-headers.spec.ts",
        "no-window-prompts.spec.ts",
        "onboarding-no-duplicate.spec.ts",
        "perf-source-bridge-envelope.spec.ts",
        "rust-source-navigation.spec.ts",
        "search-command-v2.spec.ts",
        "status-bar-region.spec.ts",
        "task150-first-frame.spec.ts",
        "task151-reload-warn.spec.ts",
        "task154-inspector-enter.spec.ts",
        "task160-world-dirty-reload.spec.ts",
        "task161-positional-sensors.spec.ts",
        "task341-dock-badges-output.spec.ts",
        "task373-gallery.spec.ts",
        "task38-opfs-interruption.spec.ts",
        "task39-real-import.spec.ts",
        "task41-canonical-game.spec.ts",
        "task46-shared-uat-scenarios.spec.ts",
        "task452-platformer-jump.spec.ts",
        "task540-inspector-validation.spec.ts",
        "task50-import-reimport.spec.ts",
        "tour-completed-persistence.spec.ts",
        "tutorial-walkthrough.spec.ts",
        "ui-entity-creation.spec.ts",
        "useHotReloadStatus.spec.ts",
        "ux-cheatsheet.spec.ts",
        "ux-commands.spec.ts",
        "ux-dock.spec.ts",
        "ux-drag-dock.spec.ts",
        "ux-floating-panel.spec.ts",
        "ux-menubar.spec.ts",
        "ux-multi-select.spec.ts",
        "ux-onboarding.spec.ts",
        "ux-search.spec.ts",
        "ux-themes.spec.ts",
        "ux-tier2-panel-polish.spec.ts",
        "ux-toasts.spec.ts",
        "ux-toolbar.spec.ts",
        "ux-welcome.spec.ts",
        "ux-workspaces.spec.ts",
      ],
    },
    {
      name: "serial",
      testMatch: [
        "webmcp-real-session.spec.ts",
        "task810-entity-create-parity.spec.ts",
        "rig-studio.spec.ts",
        "atlas-studio.spec.ts",
        "atlas-texture-set.spec.ts",
        "sprite-studio.spec.ts",
        "rig-instances.spec.ts",
        "task758-studio-window.spec.ts",
        "task764-atlas-window.spec.ts",
        "task763-sprite-studio-window.spec.ts",
        "task765-sprite-to-atlas.spec.ts",
        "task766-atlas-set-delivery.spec.ts",
        "task782-resource-definition.spec.ts",
        "task776-sound-studio-window.spec.ts",
        "task760-rig-scope.spec.ts",
        "task759-studio-layout.spec.ts",
        "task761-rig-animation-tracks.spec.ts",
        "task762-rig-rotation-key.spec.ts",
        "task767-sprite-clips.spec.ts",
        "task791-build-track.spec.ts",
        "task792-gravedad-edit.spec.ts",
        "task774-illumination-studio.spec.ts",
        "task777-localization-hud.spec.ts",
        "task772-physics-studio.spec.ts",
        "task780-logic-graph-fullscreen.spec.ts",
        "task783-scene-return.spec.ts",
        "task788-play-tick-inspection.spec.ts",
        "task793-capability-consultation.spec.ts",
        "task785-character-recipe.spec.ts",
        "task790-studio-cost.spec.ts",
        "task778-screen-flow-window.spec.ts",
        "task781-code-editor-return.spec.ts",
        "task787-diagnostic-navigation.spec.ts",
        "task808-provenance.spec.ts",
      ],
      workers: 1,
    },
    {
      name: "tasks",
      testMatch: [
        "app-characterization.spec.ts",
        "hierarchy-logic-actions.spec.ts",
        "load-sample-real-loader.spec.ts",
        "logic-recipe-picker.spec.ts",
        "mode-context-bar.spec.ts",
        "multi-scene.spec.ts",
        "onboarding-no-duplicate.spec.ts",
        "open-demo-plataformas-gui.spec.ts",
        "task138-unsaved-guard.spec.ts",
        "task155-batch-import.spec.ts",
        "task156-open-logic-destination.spec.ts",
        "task157-canvas-drag.spec.ts",
        "task163-translate-trigger.spec.ts",
        "task165-drag-translate-trigger.spec.ts",
        "task167-space-pan.spec.ts",
        "task168-persisted-edge-visible.spec.ts",
        "task26-scene-rename.spec.ts",
        "task27-document-navigation.spec.ts",
        "task28-document-navigation.spec.ts",
        "task340-render-count.spec.ts",
        "task340-scenes-error.spec.ts",
        "task38-opfs-interruption.spec.ts",
        "task44-revision-events.spec.ts",
        "task53-scene-refresh.spec.ts",
        "task72-export-render.spec.ts",
        "tutorial-walkthrough.spec.ts",
        "ux-onboarding.spec.ts",
        "ux-welcome.spec.ts",
        "task442-wasm-availability.spec.ts",
        "task444-scene-navigation.spec.ts",
        "task446-action-catalog.spec.ts",
        "task448-about-version.spec.ts",
        "task451-duplicate-key.spec.ts",
        "task453-logicbinding-problems.spec.ts",
        "task454-scene-tabs.spec.ts",
        "task455-add-component-degraded.spec.ts",
        "task456-asset-add-entity.spec.ts",
        "task457-cta-consistency.spec.ts",
        "task458-single-scene-dirty-guard.spec.ts",
        "task459-logic-capability.spec.ts",
        "task464-shared-availability.spec.ts",
        "task467-logic-binding-change.spec.ts",
        "task472-rejected-entity-selection.spec.ts",
        "task474-multiselect.spec.ts",
        "task483-logic-read-health.spec.ts",
        "task485-logic-binding-domain.spec.ts",
        "task486-duplicate-cardinality.spec.ts",
        "task488-provisional-scene-identity.spec.ts",
        "task493-first-save-identity.spec.ts",
        "task496-selection-intent.spec.ts",
        "task504-save-receipt.spec.ts",
        "task505-custody-real.spec.ts",
        "task512-selection-history.spec.ts",
        "task537-multi-scene.spec.ts",
        "task538-open-sample-guard.spec.ts",
        "task539-new-scene-empty.spec.ts",
        "task541-undo-history-state.spec.ts",
        "task542-load-no-saved-project.spec.ts",
        "task543-example-cta.spec.ts",
        "task545-hierarchy-search-empty.spec.ts",
        "task546-compact-mode-surface.spec.ts",
        "task551-mode-focus-escape.spec.ts",
        "task552-playground-language.spec.ts",
        "task553-chrome-consolidation.spec.ts",
        "task556-lumi-import.spec.ts",
        "task557-lumi-gui.spec.ts",
        "task559-lumi-cross.spec.ts",
        "task561-lumi-hybrid-e014.spec.ts",
        "task562-discovery-measure.spec.ts",
        "task568-lumi-camera-hud.spec.ts",
        "task570-discovery.spec.ts",
        "task571-play-match-surface.spec.ts",
        "task573-create-activates.spec.ts",
        // TASK-786: agent proposal review (preview diffs, jump,
        // verified apply, expiry) — untagged focal, tasks project.
        "task786-agent-proposal-review.spec.ts",
      ],
    },
    {
      name: "dedicated",
      testMatch: [
        "task269-playground.spec.ts",
        "task343-problems-validation-link.spec.ts",
        "task345-workbench-ops-guard.spec.ts",
        "task350-disabled-reasons.spec.ts",
        "task358-first-visible.spec.ts",
        "task362-play-preview-banner.spec.ts",
        "task363-undo-selection.spec.ts",
        "task364-focus-order.spec.ts",
        "task365-cheatsheet.spec.ts",
        "task366-readable-labels.spec.ts",
        "task367-console-filter.spec.ts",
        "task369-playground-replay.spec.ts",
        "task379-problems-template.spec.ts",
        "task380-compact-tools-dock.spec.ts",
        "task382-sprite-diagnostic-prune.spec.ts",
        "task428-snapshot-observation.spec.ts",
        "task438-coherent-observation.spec.ts",
      ],
      workers: 1,
    },
    {
      name: "wide",
      testMatch: [
        "task57-sprite-image.spec.ts",
        "task58-sprite-material.spec.ts",
        "task775-sprite-material-compare.spec.ts",
        "task59-animation-clips.spec.ts",
        "task60-animation-logic.spec.ts",
        "task63-texture-profiles.spec.ts",
        "task65-png-route.spec.ts",
        "task66-clip-markers.spec.ts",
        "task67-logic-node-fields.spec.ts",
        "task68-sprite-diagnostics.spec.ts",
        "task69-asset-navigator.spec.ts",
        "task70-visible-failure-feedback.spec.ts",
        "task71-export-dialog.spec.ts",
        "task73-direct-logic-binding.spec.ts",
        "task74-logic-roundtrip.spec.ts",
        "task75-tilesets.spec.ts",
        "task76-export-code.spec.ts",
        "task78-addcomponent-defaults.spec.ts",
        "task79-instance-overrides.spec.ts",
        "task80-auto-layer-search.spec.ts",
        "task81-logic-delete-disconnect.spec.ts",
        "task82-clip-lifecycle.spec.ts",
        "task83-world-workspace.spec.ts",
        "task84-residual-visible-errors.spec.ts",
        "task85-corrupt-png-import.spec.ts",
        "task86-apply-back-removed.spec.ts",
        "task87-first-contact.spec.ts",
        "task89-honest-ui.spec.ts",
        "task91-menu-honesty.spec.ts",
        "task94-clip-rename.spec.ts",
        "task419-clip-delete-assign.spec.ts",
      ],
      use: { viewport: { width: 1600, height: 1000 } },
    },
    {
      name: "w800",
      testMatch: [
        "task114-escape-focus.spec.ts",
        "task116-tile-canvas.spec.ts",
        "task117-autointgrid-layers.spec.ts",
        // TASK-757: World level open/return journey (1280x800 group
        // next to the same-density asset/map studio focals).
        "task757-world-open-level.spec.ts",
        // TASK-770: full-window World topology editing (1280x800
        // group next to task757).
        "task770-world-fullscreen.spec.ts",
        // TASK-771: reproducible region regeneration review in Mundo
        // (1280x800 group next to task770).
        "task771-world-region-regen.spec.ts",
        "task768-map-studio.spec.ts",
        // TASK-769: terrain-rule preview (input/result same framing,
        // affected-only highlight, cancel/apply) next to task768.
        "task769-auto-layer-preview.spec.ts",
        "task88-panel-density.spec.ts",
        "task92-menu-undo.spec.ts",
        "task93-menubar-honesty.spec.ts",
        "task95-command-palette.spec.ts",
        "task96-tiles-gui.spec.ts",
        "task97-focus-after-create.spec.ts",
        "task98-layers-tile-row.spec.ts",
      ],
      use: { viewport: { width: 1280, height: 800 } },
    },
    {
      name: "task42",
      testMatch: ["task42-first-contact-a11y.spec.ts"],
      timeout: 180_000,
      use: { baseURL: "http://localhost:5221" },
    },
  ],
});
