import { defineConfig, devices } from "@playwright/test";

/**
 * Domain cohort — domain-specific tests (scene/asset/logic/code modules).
 *
 * TASK-335: one Playwright process for the whole cohort. Two projects:
 * `chromium` carries the tag filter that has always gated this cohort
 * (domain-line specs; the gate matched the @domain tag in test titles),
 * and `dedicated` carries the former isolated-port harness specs
 * (task30/task36), whose own configs had no tag filter. Per-task
 * tagline: when a test fails in one module, only that module's cases
 * fail here; no cross-module cascade.
 *
 * TASK-478: each file is declared exactly once, in its project's
 * testMatch below; the static inventory derives the cohort union
 * from the projects (spec-coverage.mjs configProjects). There is
 * no top-level list to keep in sync — removing a file from its
 * project removes it from coverage, and the --list discovery
 * contrast (playwright-discovery.mjs, Full gate) verifies that
 * Playwright discovers every declared pair.
 *
 * TASK-449: task443/task445 (@domain focal specs) absorbed into the
 * chromium project the same way TASK-447 was; their dedicated
 * playwright.taskXXX.config.ts remain focal launchers on own ports.
 * TASK-468: task450/task465 (@domain focal specs) absorbed the same
 * way; playwright.task465.config.ts remains a focal launcher.
 * TASK-478: task469/task470/task476 (@domain focal specs) absorbed
 * the same way; their playwright.taskXXX.config.ts remain focal
 * launchers on own ports.
 * TASK-489: task471/task484 (@domain focal specs, R9+R10 wave)
 * absorbed the same way; playwright.task471.config.ts and
 * playwright.task484.config.ts remain focal launchers on own ports.
 * TASK-554: task547/task548/task549/task550 (@domain focal specs,
 * UX wave) absorbed the same way; their playwright.taskXXX.config.ts
 * remain focal launchers on own ports.
 */
export default defineConfig({
  testDir: "./tests",

  // TASK-297: raised from 120_000 so tagged specs migrated from
  // per-task configs with longer timeouts (task27) keep their budget;
  // expect timeout below is unchanged.
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5173",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "node tests/fixtures/mock-ai-proxy.mjs",
      url: "http://localhost:11436/health",
      reuseExistingServer: true,
      timeout: 10_000,
      stdout: "ignore",
      stderr: "pipe",
    },
    {
      command: "npx vite",
      url: "http://localhost:5173",
      reuseExistingServer: true,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      // TASK-388: cap workers. Uncapped inherits the global default
      // (50% of CPUs = 32 here); the merged baseline ran 213p/24f with
      // toBeVisible timeouts under self-generated load ~24-27. The
      // specs absorbed by TASK-335 ran green at concurrency 1 in their
      // former per-task processes.
      workers: 4,
      grep: /@domain/,
      testMatch: [
        "anchor-sync.spec.ts",
        "app-container-double-init.spec.ts",
        "asset-pipeline.spec.ts",
        "asset-thumbnails.spec.ts",
        "auto-layer.spec.ts",
        "bsn-import.spec.ts",
        "bsn-roundtrip.spec.ts",
        "cross-resource-atomicity.spec.ts",
        "delete-key.spec.ts",
        "e2e/logic-graph-rf.spec.ts",
        "engine-init-recovery.spec.ts",
        "entity-drag-drop.spec.ts",
        "export.spec.ts",
        "hierarchy-badges.spec.ts",
        "hierarchy-logic-actions.spec.ts",
        "inspector-logic-actions.spec.ts",
        "inspector-logic-bindings.spec.ts",
        "inspector-multiselect.spec.ts",
        "inspector-override.spec.ts",
        "inspector-zones.spec.ts",
        "logic-recipe-picker.spec.ts",
        "menu-controls.spec.ts",
        "mid-apply-restore.spec.ts",
        "plugin-permission.spec.ts",
        "project-asset-browser.spec.ts",
        "rename-inline.spec.ts",
        "runtime-preview-v2.spec.ts",
        "scene-component-authoring.spec.ts",
        "scene-instance-placement.spec.ts",
        "schema-authoring.spec.ts",
        "selected-entity.spec.ts",
        "task15-typed-api.spec.ts",
        "task16-sceneapi-reparent.spec.ts",
        "task18-asset-logic-api.spec.ts",
        "task26-scene-rename-feature.spec.ts",
        "task27-document-navigation.spec.ts",
        "task29-hierarchy-index.spec.ts",
        "task29-hierarchy-search.spec.ts",
        "task31-inspector-overrides.spec.ts",
        "task32-semantic-tokens.spec.ts",
        "task347-studio-menu-modes.spec.ts",
        "task443-boot-menus.spec.ts",
        "task445-reparent-probe.spec.ts",
        "task447-course-add-component.spec.ts",
        "task450-world-layout-policy.spec.ts",
        "task465-reparent-real.spec.ts",
        "task465-reparent-validation.spec.ts",
        "task469-save-failure-keeps-draft.spec.ts",
        "task470-open-file-guard.spec.ts",
        "task471-code-list-polling.spec.ts",
        "task476-hierarchy-search-cutoff.spec.ts",
        "task476-hierarchy-virtualized-search.spec.ts",
        "task484-undo-redo-real.spec.ts",
        "task492-last-edit-intent.spec.ts",
        "task510-code-leave-gate.spec.ts",
        "task518-stay-on-active-click.spec.ts",
        "task547-code-context-bar.spec.ts",
        "task548-code-visible-save.spec.ts",
        "task549-code-back.spec.ts",
        "task550-toast-feedback.spec.ts",
        "task45-command-catalog.spec.ts",
        "tileset.spec.ts",
        "window-surface-fitness.spec.ts",
        "world-workspace.spec.ts",
      ],
      use: { ...devices["Desktop Chrome"] },
    },
    {
      // Former tests/task30 + tests/task36 isolated-port harness specs:
      // no tag filter (their configs had none), serial like their
      // single-file lines. Shared 5173 server per the TASK-297
      // sequential-gate rationale for retired dedicated ports.
      name: "dedicated",
      workers: 1,
      testMatch: [
        "task30-hierarchy-a11y.spec.ts",
        "task36-hierarchy-virtualization.spec.ts",
      ],
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
