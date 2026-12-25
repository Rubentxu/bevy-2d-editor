---
id: TASK-439
title: Acceso a sesión con contención explícita
status: In Progress
assignee: []
created_date: '2026-12-25T21:08:41Z'
updated_date: '2026-12-25T21:50:33Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:session
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 439000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Caracterizar spin de 10000 intentos y bloqueo de lectura; eliminar espera inútil sin cambiar garantías.
Reserva: session
Referencias: crates/editor-model/src/ports.rs
Antecedentes: TASK-282, TASK-401
Verificado al integrar: spin de 10000 intentos en ports.rs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Distinguir ausencia, contención y fallo
- [ ] #2 Pruebas focales de reentrada y concurrencia sin bloqueo indefinido
- [ ] #3 Medir coste y preservar contratos de adaptadores
<!-- AC:END -->
