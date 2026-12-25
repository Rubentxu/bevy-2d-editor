---
id: TASK-414
title: Diagnósticos de perfiles de textura sin pérdida de causa
status: In Progress
assignee: []
created_date: '2026-12-25T14:53:37Z'
updated_date: '2026-12-25T16:24:09Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:preview
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 414000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Distinguir ausencia legítima de error de lectura, JSON o perfil inválido; conservar fallback visual.
Reserva: PREVIEW
Referencias: crates/editor-bevy/src/preview_runtime.rs
Antecedentes: TASK-230, TASK-242, TASK-382
Verificación: Tests de perfiles y diagnóstico
Sucesora residual de TASK-230, TASK-242, TASK-382 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ausencia y fallo producen diagnósticos distintos.
- [ ] #2 Sampler por defecto preservado; Asset Doctor recibe causa útil mediante contrato existente.
- [ ] #3 Pruebas de sidecar válido, ausente e inválido.
<!-- AC:END -->
