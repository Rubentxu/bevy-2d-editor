---
id: TASK-390
title: Identidad fiable de evidencias entre gates
status: Done
assignee: []
created_date: '2026-12-25T11:00:03Z'
updated_date: '2026-12-25T11:08:21Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - area:ci
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: high
type: task
ordinal: 390000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
quick.pipeline.kts:89-97; el fingerprint no incluye contenido de archivos nuevos. Reutilizar el mecanismo existente, sin otro cache.
Ámbito: pipelines/ci/quick.pipeline.kts; pipelines/gates/contracts.pipeline.kts
Referencias: TASK-296, TASK-348
Verificación: tests de identidad y consumidor; Quick y Contracts afectados
Sucesora residual de TASK-296, TASK-348 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
Autoridad resuelta al integrar: Backlog.md es la autoridad del trabajo en este repo (el anexo de AGENTS.md sobre SDDK habla del proyecto SDDK); sin segundo gestor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cambios relevantes rastreados y no rastreados invalidan receipts; inputs equivalentes permiten reutilización.
- [x] #2 Consumidor rechaza evidencia ausente, incompatible o fallida; comprobar casos negativos y positivos.
- [x] #3 Quick conserva presupuesto y no se repiten checks válidos.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: quick SUCCESS en 9s con receipt nuevo (f3d471f) tras el cambio de formula. La huella ahora hashea contenido de no rastreados (bug viejo reproducido y corregido por el worker); el consumidor valida JSON con igualdad exacta y degrada a RUN completo ante ausencia/stale/falsificacion. Espejo JS en backlog-close.mjs byte-identico. Pipeline contracts completo no corrido de principio a fin (stages validados extraidos + compile-only): declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
