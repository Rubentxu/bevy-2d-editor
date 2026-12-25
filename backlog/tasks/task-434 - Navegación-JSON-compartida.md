---
id: TASK-434
title: Navegación JSON compartida
status: In Progress
assignee: []
created_date: '2026-12-25T21:08:02Z'
updated_date: '2026-12-25T21:30:41Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:history
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 434000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extraer solo navegación técnica repetida, no semántica de comandos.
Reserva: history
Referencias: crates/editor-model/src/{asset_operation_log,logic_operation_log}.rs
Antecedentes: ADR-0007
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Preservar ADR-0007 y errores de dominio
- [ ] #2 No crear campos ausentes y devolver valor anterior sin copia innecesaria
- [ ] #3 Pruebas de rutas vacías, inexistentes, no objeto e inversas
<!-- AC:END -->
