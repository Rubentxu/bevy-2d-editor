---
id: TASK-447
title: Escenarios didácticos como regresiones consumibles
status: In Progress
assignee: []
created_date: '2026-12-25T22:03:03Z'
updated_date: '2026-12-25T23:17:09Z'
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
- [ ] #1 Un escenario real Add Component se ejecuta sin vídeo y verifica resultado visual y semántico; falla si no hay efecto.
- [ ] #2 Reutilizar runner y fixtures existentes; medir coste y seleccionar por impacto, sin añadir suite completa al Quick.
- [ ] #3 Separar artefactos de curso y producto, confirmar autoridad y permisos de ambos repos; evidencia con revisión y resultado real.
<!-- AC:END -->
