---
id: TASK-791
title: Seguir el mismo build desde preparación hasta exportación
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:05Z'
updated_date: '2026-12-30T02:02:03Z'
labels:
  - estudios-2d
  - entrega
  - agent-first
dependencies: []
references:
  - frontend/src/components/BuildExportDialog.tsx
  - crates/editor-application/src/doctor/game_plan.rs
  - crates/editor-application/src/doctor/game_build.rs
  - frontend/src/services/webmcp-build.ts
priority: high
ordinal: 791000
workflow_history:
  - at: '2026-12-29T10:46:05Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La ventana de entrega debe distinguir la transferencia web del ensamblado nativo, con identidad y estado comprobables.

Reutilizar TASK-586, TASK-588, TASK-589, TASK-601, TASK-641, TASK-750. Punto de entrada en frontend/src/components/BuildExportDialog.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir Entrega con escena o campaña inicial, diagnóstico de dependencias y destino Linux. Seguir preparación, construcción, cancelación, verificación y exportación por ID.
- [ ] #2 Comparar game.plan, game.build, game.status, game.verify y game.export con la solicitud web build.prepare y la respuesta del host autorizado. Recuperar la misma revisión, huella y artefacto.
- [ ] #3 Sin host mostrar la solicitud pendiente. Rechazar revisión antigua, rutas fuera del proyecto y plantilla incompatible. Tras fallo conservar el paquete previo.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T02:02:03Z

---

Claim: mcode/task-791 worktree /var/tmp/mcode-791 reserved by mcode-goal implementer; base origin/main 7e333c2

---
<!-- COMMENTS:END -->
