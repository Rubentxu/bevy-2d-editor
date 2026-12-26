---
id: TASK-505
title: Hacer recuperable la custodia desde la sesión gráfica y refrescar preview
status: In Progress
assignee: []
created_date: '2026-12-26T18:05:35Z'
updated_date: '2026-12-26T18:08:35Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:rust
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 505000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los nuevos exports de custodia no aparecen en engine-bridge ni EditorGateway; restauración no invalida estado del preview. No repetir mutación al recuperar; consumidor puede distinguir pendiente y resuelto. Completar testigo WASM no ejecutado en 490, no recrear tarea original. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-B y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Estado de custodia observable por gateway y UI, edición bloqueada únicamente mientras recuperación pendiente; restablecimiento fallido conserva origen e historial. Carga/cambio/discard incompatibles conservan origen e historial, sin fabricar escena sustituta.
- [ ] #2 Recuperación satisfactoria no repite comando y actualiza snapshot, historial y preview mediante invalidación existente.
- [ ] #3 Probar efecto real en consumidor WASM sobre revisión identificada, sin depender de GPU para lógica; mantener tests de doble fallo y no cambiar sesiones ajenas.
<!-- AC:END -->
