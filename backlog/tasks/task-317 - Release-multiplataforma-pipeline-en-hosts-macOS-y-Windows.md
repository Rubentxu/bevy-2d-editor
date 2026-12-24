---
id: TASK-317
title: 'Release multiplataforma: pipeline en hosts macOS y Windows'
status: In Progress
assignee: []
created_date: '2026-12-24T15:49:40Z'
updated_date: '2026-12-24T18:35:47Z'
labels:
  - distribution
  - release
dependencies: []
references:
  - docs/distribution-plan.md
priority: low
ordinal: 317000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
§2/§10.7 del plan: la construcción probada es solo x86_64-unknown-linux-gnu (host actual); RELEASE_TARGET ya parametriza el sufijo y los mismos scripts corren en cada host. Repetir el pipeline de release en hosts macOS y Windows reales, con smoke por plataforma desde los bytes de cada candidato, sin afirmar compatibilidad no probada. Los usuarios de esas plataformas hoy solo pueden compilar desde fuente.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Artefactos macOS y Windows producidos por el mismo pipeline con smoke PASS por plataforma registrado
- [ ] #2 La release publica los assets por plataforma o declara explícitamente qué plataformas quedan fuera y por qué
<!-- AC:END -->
