---
id: TASK-447
title: Escenarios didácticos como regresiones consumibles
status: Done
assignee: []
created_date: '2026-12-25T22:03:03Z'
updated_date: '2026-12-25T23:22:53Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:course-contract
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 447000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L9: reutilizar acciones y postcondiciones del curso mediante adaptador mínimo, sin grabación ni TTS en CI.
Reserva: course-contract
Referencias: Playwright existente, factoria-bevy2d-editor/graba_editor.mjs (ruta externa por confirmar)
Antecedentes: TASK-399, TASK-403, TASK-425
Origen: feedback del curso (R7 ampliado, evidencia E-*/L9 del paquete); sin milestone nuevo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un escenario real Add Component se ejecuta sin vídeo y verifica resultado visual y semántico; falla si no hay efecto.
- [x] #2 Reutilizar runner y fixtures existentes; medir coste y seleccionar por impacto, sin añadir suite completa al Quick.
- [x] #3 Separar artefactos de curso y producto, confirmar autoridad y permisos de ambos repos; evidencia con revisión y resultado real.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 2eab215 (worker: spec focal 3 passed en 15.1s con lane negativa sin efecto, guard sin superficie de grabacion, cableado en cohorte domain y selector L3 fuera del Quick). Repo del curso localizado y leido sin escribir en el (sin autoridad confirmada). Derivada de la oleada detectada por supervision: specs dedicadas 442-446/448 huerfanas en inventario y rustIgnoredUnwired 13>12 por el bench de TASK-436 -> sucesora TASK-449.
<!-- SECTION:FINAL_SUMMARY:END -->
