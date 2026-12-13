---
id: TASK-76
title: export_code devuelve un Map y el modal de exportacion nunca muestra el codigo
status: In Progress
assignee: []
created_date: '2026-12-13T12:02:04Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 76000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-70 con evidencia E2E: export_code devuelve un Map JS ([object Map], sin .source), asi que el textarea del modal de exportacion esta siempre vacio en el commit base. Afecta a la carga de datos del modal (servicio code-export / forma del retorno del bridge), no al handler de copiar. Relacionado con TASK-71 (modal de exportacion accesible y avisos navegables): sin este arreglo el modal no puede mostrar codigo ni avisos reales.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Al exportar una escena, el modal muestra el codigo generado en el textarea (no vacio)
- [ ] #2 La forma del retorno de export_code esta tipada y cubierta por un test o spec que lee .source
- [ ] #3 Los avisos de exportacion con entity_stable_id llegan al modal (reutilizable por TASK-71)
<!-- AC:END -->
