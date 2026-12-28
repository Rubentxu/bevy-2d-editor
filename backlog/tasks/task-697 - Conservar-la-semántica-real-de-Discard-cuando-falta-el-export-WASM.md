---
id: TASK-697
title: Conservar la semántica real de Discard cuando falta el export WASM
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-28T21:40:35Z'
updated_date: '2026-12-28T23:56:55Z'
labels:
  - r26
  - r26-b06
  - frontend
dependencies: []
priority: high
ordinal: 697000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b06 · P0 · fuentes: R26-01
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El fallback scene_switch_commit no equivale a discard y puede confirmar el efecto equivocado.

Propietario funcional: frontend. Alcance candidato: frontend/src/engine-bridge.ts, frontend/src/services/scenes.ts, frontend/src/hooks/useSceneHandlers.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-138, TASK-444, TASK-538.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/engine-bridge.ts#L1594
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/services/scenes.ts#L66
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L2665
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L2504

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proof de bridge y servicios scenes existente, con fixture ausencia de export.
- Playwright focal de guardado y descarte (seleccionar specs TASK-138/444 existentes).

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sin binding de discard, error/capability no disponible tipado sin invocar commit ni perder borrador o diálogo.
- [ ] #2 Con binding real, descartar y reabrir demuestra que la edición no persiste; Save y Cancel conservan semántica.
- [ ] #3 Fixture de puente degradado y recorrido real; registrar NOT_RUN cuando el navegador no esté disponible.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-28T23:56:55Z

---

Reserva mcode-goal (sesión MiniMax Code): la implementación 11a0ed4 ya está en main; esta reserva cubre el rerun pendiente del journey Playwright TASK-138/444 (AC2/AC3) en worktree aislado /tmp/mcode-697. No duplicar; coordinar con la sesión muse.

---
<!-- COMMENTS:END -->
