---
id: TASK-454
title: Las pestanas por escena no se renderizan en el header
status: Done
assignee: []
created_date: '2026-12-26T00:56:33Z'
updated_date: '2026-12-26T02:44:42Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: medium
type: bug
ordinal: 454000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-25): con varias escenas abiertas, las pestanas por escena (SceneTabs) no aparecen; solo se ve la escena activa. Impide navegar entre escenas abiertas y ver cual esta sucia. Revisar el montaje condicional de SceneTabs y anclarlo al estado de documentos abiertos. Registro E-011.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Abrir dos escenas muestra dos pestanas navegables
- [x] #2 El punto de suciedad se ve en la pestana activa y en las inactivas
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre ea5d5de (worker: spec focal verde con recorrido pre-fix 0 pestanas -> corregido, regresiones 444 y multi-scene verdes). Causa real distinta del montaje: la escena activa sin registro (pre-first-save) no tenia pestana porque la lista venia solo del registro; useScenes reconcilia desde el snapshot o sintetiza la pestana activa. Las pestanas siempre montan en CenterDock; solo desaparecen en compacto <1280px con otra pestana activa, comportamiento declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
