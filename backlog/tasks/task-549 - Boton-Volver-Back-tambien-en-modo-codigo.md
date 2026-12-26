---
id: TASK-549
title: Boton Volver (Back) tambien en modo codigo
status: In Progress
assignee: []
created_date: '2026-12-26T20:39:45Z'
updated_date: '2026-12-26T21:26:30Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 549000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2): Logica tiene 'Back' funcional; Codigo no (count=0), la unica salida es descubrir DocumentTabs o cerrar pestana. El handler guardado ya se usa en logica (AppShell).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Modo codigo ofrece la misma via de retorno que logica, con la guardia de no-guardados de TASK-510 intacta
<!-- AC:END -->
