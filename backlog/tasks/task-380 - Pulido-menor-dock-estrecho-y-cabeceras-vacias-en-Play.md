---
id: TASK-380
title: 'Pulido menor: dock estrecho y cabeceras vacias en Play'
status: Done
assignee: []
created_date: '2026-12-24T22:16:22Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 380000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Dos residuales menores de la re-auditoria final: (1) a 900px, abrir el dock Tools desde el rail ocupa casi todo el alto y el lienzo deja de verse: hay que acotar su altura en compacto (max-height con scroll interno del panel, patron del resto de docks). (2) En Play el banner dice que Outline y Properties estan hidden pero sus cabeceras vacias siguen visibles: o las cabeceras se ocultan en preview o el texto deja de afirmar que estan ocultas (coherencia texto/realidad, lo minimo que lo resuelva sin redisenar el modo). Tambien el primer Tab cae en el menu File (aceptado en re-auditoria como accion principal visible): no tocar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A 900px el dock abierto no tapa el lienzo por completo (altura acotada con scroll interno)
- [x] #2 Lo que el banner de Play afirma sobre los paneles coincide con lo que se ve
<!-- AC:END -->
