---
id: TASK-437
title: Identidad de observación sin colisiones
status: In Progress
assignee: []
created_date: '2026-12-25T21:08:25Z'
updated_date: '2026-12-25T21:20:55Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:observation
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 437000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evitar reutilización de token al recargar la misma escena; generación propiedad de sesión.
Reserva: observation
Referencias: crates/editor-model/src/scene_focus.rs
Antecedentes: TASK-53, TASK-428
Verificado al integrar: limite de token reutilizado al refocus (contador 1) ya declarado en el cierre de TASK-428; aqui se convierte en trabajo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Refocus y reload de misma escena no reutilizan token
- [ ] #2 No cambiar hash de contenido ni CAS
- [ ] #3 Pruebas de cambio de escena, sesión y mutaciones
<!-- AC:END -->
