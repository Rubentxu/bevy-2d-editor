---
id: TASK-390
title: Identidad fiable de evidencias entre gates
status: To Do
assignee: []
created_date: '2026-12-25T11:00:03Z'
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
- [ ] #1 Cambios relevantes rastreados y no rastreados invalidan receipts; inputs equivalentes permiten reutilización.
- [ ] #2 Consumidor rechaza evidencia ausente, incompatible o fallida; comprobar casos negativos y positivos.
- [ ] #3 Quick conserva presupuesto y no se repiten checks válidos.
<!-- AC:END -->
