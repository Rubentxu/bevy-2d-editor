---
id: TASK-476
title: Detener la búsqueda al alcanzar una rama ya incluida
status: In Progress
assignee: []
created_date: '2026-12-26T09:49:52Z'
updated_date: '2026-12-26T10:03:08Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 476000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-H · TASK-29, TASK-36. hierarchy-index.ts. Usar busqueda.patch como candidato medido. No introducir cachés globales. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado H y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Igualar resultados, orden de filas y de identificadores en casos con ciclos, duplicados, ausencias y búsqueda vacía
- [ ] #2 Como máximo una consulta a parentById por identificador distinto en cadenas y estrellas de 2000 elementos con coincidencia total
- [ ] #3 Probar filtrado, limpieza y selección en árbol virtualizado. Medir interacción antes de anunciar mejora en milisegundos
<!-- AC:END -->
