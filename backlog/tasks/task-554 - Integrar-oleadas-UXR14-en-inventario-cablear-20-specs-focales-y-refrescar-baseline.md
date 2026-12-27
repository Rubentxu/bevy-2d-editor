---
id: TASK-554
title: >-
  Integrar oleadas UX+R14 en inventario: cablear 20 specs focales y refrescar
  baseline
status: Done
assignee: []
created_date: '2026-12-27T08:30:32Z'
updated_date: '2026-12-27T08:47:15Z'
labels:
  - agent-first
  - ux
  - r14
  - testing
dependencies: []
priority: high
ordinal: 554000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
No ejecutes el FULL: integra los artefactos de verificacion de las oleadas UX (TASK-537..553) y R14 (TASK-520..536) en el inventario/pipeline oficial. Medido tras cerrar ambas: 20 specs huerfanas (bundle-autonomous, pwa-install-update, task523-project-backup, task537-multi-scene, task538-open-sample-guard, task539-new-scene-empty, task540-inspector-validation, task541-undo-history-state, task542-load-no-saved-project, task543-example-cta, task544-icon-names-escape, task545-hierarchy-search-empty, task546-compact-mode-surface, task547-code-context-bar, task548-code-visible-save, task549-code-back, task550-toast-feedback, task551-mode-focus-escape, task552-playground-language y una mas del listado completo). Cablear cada spec a su config+pipeline con el patron de TASK-503/519 (declarations en cohortes, referencias, pines si la politica los exige; configs focales playwright.task*.config.ts quedan como launchers en puertos propios), refrescar baseline solo con conteos medidos, y re-aislar cualquier regresion que el cableado destape sin debilitar asserts. Objetivo: inventory/orphans/budget en verde con 0 huerfanas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 inventory.mjs/orphans.mjs/budget.mjs en verde: 0 specs huerfanas de UX+R14
- [x] #2 Cada spec cableada ejecuta en su gate declarado segun politica sin debilitar asserts
- [x] #3 Baseline refrescado solo con conteos medidos (specsTotal/rustIgnoredUnwired segun corresponda)
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico el trio en HEAD: inventory PASS, orphans 0, budget PASS sobre 61b9b07. Las 20 specs de las oleadas UX+R14 quedan cableadas en sus cohortes con baseline refrescado por conteo medido, sin debilitar asserts.
<!-- SECTION:FINAL_SUMMARY:END -->
