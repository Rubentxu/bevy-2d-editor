---
id: TASK-414
title: Diagnósticos de perfiles de textura sin pérdida de causa
status: Done
assignee: []
created_date: '2026-12-25T14:53:37Z'
updated_date: '2026-12-25T16:27:28Z'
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
- [x] #1 Ausencia y fallo producen diagnósticos distintos.
- [x] #2 Sampler por defecto preservado; Asset Doctor recibe causa útil mediante contrato existente.
- [x] #3 Pruebas de sidecar válido, ausente e inválido.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: sidecar 4/4 sobre 93e6bf8. Antes Option colapsaba ausencia/IO/JSON/perfil invalido en None silencioso; ahora TextureProfileRead distingue Absent (sin entrada, limpia fallo previo) de Failed{read_error|invalid_json|invalid_profile} con detail util hacia Asset Doctor por el snapshot existente, sampler por defecto preservado. E2E navegador TASK-63 no ejecutado: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
