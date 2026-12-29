---
id: TASK-759
title: Recuperar distribución y foco por estudio sin perder la escena
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:55Z'
updated_date: '2026-12-29T20:04:47Z'
labels:
  - estudios-2d
  - navegación
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/Dock/DockLayout.tsx
  - frontend/src/components/AppShell.tsx
  - frontend/src/components/CommandPalette.tsx
priority: high
ordinal: 759000
workflow_history:
  - at: '2026-12-29T10:45:55Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Al alternar herramientas se pierde el contexto y los atajos pueden modificar la escena de fondo.

Reutilizar TASK-134, TASK-364, TASK-481, TASK-553. Punto de entrada en frontend/src/components/Dock/DockLayout.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reordenar o plegar paneles en Rigging y volver mantiene su disposición propia. Restablecerla no cambia Escena. Ctrl+K muestra solo destinos disponibles o explica sus requisitos.
- [ ] #2 Cambiar foco, tema o disposición no altera el snapshot Rust, dirty, revisión ni historial de dominio. Un comando de sesión antigua no cambia el destino actual.
- [ ] #3 Prueba por teclado y lector de árbol accesible en ambos temas y al 200 %. Escape respeta el diálogo superior y restaura el invocador. Verificar foco visible y ausencia de doble despacho.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T19:31:28Z

---

Reserved by mcode-goal in worktree /var/tmp/mcode-759 branch mcode/task-759 (base origin/main 412c020). Focus: DockLayout/AppShell/CommandPalette per-studio layout+focus isolation (AC1-3). No push/close in this delegation.

---

created: 2026-12-29T20:04:47Z

---

Implementation in branch mcode/task-759: claim dbc3566, feat f6e14a5 (base 412c020). AC1 Rigging own layout (fold tree/inspector, swap sides, reset isolated from Scene dock prefs, localStorage per studio) + Ctrl+K unavailable-with-reason. AC2 StudioWindow capture guard swallows background Scene chords in studio, palette/seam re-check current destination, no Rust snapshot/dirty/revision change (spec asserts scene key + rig revision). AC3 keyboard/focus both themes + 800x450 (200% proxy), Escape defers to top dialog and restores invoker, single-dispatch toggles/palette. Evidence: tsc 0 errors; node-proofs quick PASS incl editorCommands.availability 52 assertions (wall 6.1-8.1s); inventory.test.mjs 126/126 (pins refreshed: quick 32->33, full union 201->202); budget PASS (specs 293/293, orphans 0); Playwright focal task759 3/3 (16-19s, own port 53759, fresh wasm built in worktree); regressions task758 5/5, task45 5/5, task446 6/6; lint ratchet new=0. NOT_RUN: full workspace/cargo suites, PipelineK quick/contracts/full gates, real screen reader (ARIA roles asserted in spec instead), browser zoom (halved-viewport proxy), full-cohort 5173 lane (webServer timeout in sandbox; focal lanes used). Shared-file risk: RigStudioPanel.tsx layout hunks (helpers/state/derived/toolbar/workbench) may need manual merge vs TASK-760; App.tsx +1 import/+1 prop. No push/close per delegation.

---
<!-- COMMENTS:END -->
