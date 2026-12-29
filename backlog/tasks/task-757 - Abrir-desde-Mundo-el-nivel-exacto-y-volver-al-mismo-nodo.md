---
id: TASK-757
title: Abrir desde Mundo el nivel exacto y volver al mismo nodo
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:54Z'
updated_date: '2026-12-29T13:03:00Z'
labels:
  - estudios-2d
  - navegación
  - agent-first
dependencies: []
references:
  - frontend/src/components/AppShell.tsx
  - frontend/src/components/WorldWorkspace.tsx
  - frontend/src/components/AssetAuthoringView.tsx
priority: high
ordinal: 757000
workflow_history:
  - at: '2026-12-29T10:45:55Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El doble clic en bosque-b descarta la referencia en AppShell. La prueba del prototipo vuelve a Escena.

Reutilizar TASK-83, TASK-160, TASK-450. Punto de entrada en frontend/src/components/AppShell.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con dos niveles del mismo nombre visible se abre por identidad el elegido y Volver recupera nodo y encuadre.
- [ ] #2 asset.open y la GUI resuelven el mismo documento y revisión. Una referencia perdida explica el fallo y mantiene Mundo.
- [ ] #3 Playwright reproduce el fallo y verifica nombre, identidad y rol tras recargar. Cancelar con cambios sucios conserva el origen.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:03:00Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): navegacion Mundo, tras TASK-758; worktree aislado /var/tmp/mcode-757; no duplicar.

---
<!-- COMMENTS:END -->
