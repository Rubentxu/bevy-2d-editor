---
id: TASK-477
title: Evitar repetir la comprobación general de tipos en Full
status: In Progress
assignee: []
created_date: '2026-12-26T09:50:00Z'
updated_date: '2026-12-26T10:55:04Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:testing
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 477000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-I · TASK-296, TASK-396. full.pipeline.kts 106 y 114. Solo retirar la repetición si se conserva el mismo árbol y entorno. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado I y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Full secuencial ejecuta una comprobación general y la especializada. Dist ausente y build aislado siguen protegidos
- [ ] #2 Errores introducidos por separado en src y en pruebas especializadas paran el proceso. Lint, Vite y presupuesto se mantienen
- [ ] #3 Comparar cinco ejecuciones calientes emparejadas y registrar mediana del paso y de Full. Si el ahorro es irrelevante, documentar la decisión
<!-- AC:END -->
