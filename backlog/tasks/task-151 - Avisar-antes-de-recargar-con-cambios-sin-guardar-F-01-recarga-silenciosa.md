---
id: TASK-151
title: Avisar antes de recargar con cambios sin guardar (F-01 recarga silenciosa)
status: In Progress
assignee: []
created_date: '2026-12-16T16:02:13Z'
updated_date: '2026-12-16T17:16:44Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 151000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: F-01 TASK-144/confirmado TASK-145 F-16: recargar la pagina descarta el trabajo sin aviso. Alcance: aviso (beforeunload o guard equivalente) cuando haya cambios sin guardar, sin romper flujos de tests que recargan legitimately (mecanismo de bypass documentado para specs). Criterio: editar sin guardar + recargar muestra aviso; guardar antes permite recargar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Recargar con cambios sin guardar pide confirmacion
- [ ] #2 Sin cambios (o tras guardar) la recarga procede; specs que recargan siguen verdes
<!-- AC:END -->
