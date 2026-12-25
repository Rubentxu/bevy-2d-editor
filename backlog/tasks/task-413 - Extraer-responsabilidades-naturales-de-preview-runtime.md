---
id: TASK-413
title: Extraer responsabilidades naturales de preview runtime
status: In Progress
assignee: []
created_date: '2026-12-25T14:53:30Z'
updated_date: '2026-12-25T16:20:00Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:preview
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 413000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Separar resolución de imágenes, materiales o reproducción según acoplamiento demostrado; reutilizar módulos existentes.
Reserva: PREVIEW
Referencias: crates/editor-bevy/src/preview_runtime.rs
Antecedentes: TASK-237, TASK-259, TASK-307
Verificación: Tests de responsabilidad extraída y preview focal
Sucesora residual de TASK-237, TASK-259, TASK-307 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una responsabilidad completa extraída con interfaz pequeña.
- [ ] #2 Sin nuevo ECS, registros ni wrappers redundantes.
- [ ] #3 Paridad visual y headless preservada; medir impacto de cambio.
<!-- AC:END -->
