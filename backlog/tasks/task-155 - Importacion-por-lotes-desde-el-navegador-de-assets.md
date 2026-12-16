---
id: TASK-155
title: Importacion por lotes desde el navegador de assets
status: In Progress
assignee: []
created_date: '2026-12-16T16:02:49Z'
updated_date: '2026-12-16T17:23:42Z'
labels:
  - ux
  - gui
  - import
dependencies: []
priority: medium
ordinal: 155000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: SS5.9 (goldfish CORREGIR). Importar varios PNGs (p. ej. 7 de la demo) exige repetir el flujo por fichero. Alcance: seleccion multiple en el picker del navegador con una sola cola de importacion y feedback de progreso/error por fichero. Criterio: importar carpeta/seleccion de 3+ PNGs en una accion deja los 3 en el navegador.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una accion importa >=3 ficheros y todos quedan en el navegador con feedback por fichero
- [ ] #2 Spec de import en verde
<!-- AC:END -->
