---
id: TASK-454
title: Las pestanas por escena no se renderizan en el header
status: In Progress
assignee: []
created_date: '2026-12-26T00:56:33Z'
updated_date: '2026-12-26T02:35:20Z'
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
- [ ] #1 Abrir dos escenas muestra dos pestanas navegables
- [ ] #2 El punto de suciedad se ve en la pestana activa y en las inactivas
<!-- AC:END -->
