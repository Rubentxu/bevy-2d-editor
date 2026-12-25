---
id: TASK-436
title: Presupuesto y coste del historial
status: In Progress
assignee: []
created_date: '2026-12-25T21:08:18Z'
updated_date: '2026-12-25T21:39:28Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:history
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 436000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Precisar límite de tamaño serializado y política de entrada grande; medir contador sin vector.
Reserva: history
Referencias: crates/editor-model/src/bounded_history.rs
Antecedentes: TASK-344, TASK-410
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Documentar límite flexible o estricto y fallback
- [ ] #2 Preservar historial sin expulsiones silenciosas nuevas
- [ ] #3 Comparar asignaciones y tiempo, adoptar optimización solo con beneficio
<!-- AC:END -->
