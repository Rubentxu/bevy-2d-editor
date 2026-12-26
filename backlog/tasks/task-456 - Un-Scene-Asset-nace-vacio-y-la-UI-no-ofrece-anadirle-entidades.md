---
id: TASK-456
title: Un Scene Asset nace vacio y la UI no ofrece anadirle entidades
status: In Progress
assignee: []
created_date: '2026-12-26T00:56:49Z'
updated_date: '2026-12-26T02:50:54Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: medium
type: bug
ordinal: 456000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-25): crear un Scene Asset desde el navegador lo deja sin entidades y el asset-authoring-host no ofrece add-entity ni picker para poblarlo; la unica via de contenido hoy es importar .bsn externo. Sin autoria en UI, el flujo de prefabs propios queda cojo (el curso lo rodea importando bsn). Ofrecer en asset-authoring-host el mismo flujo de entidades que la escena (add entity, componentes). Registro E-015.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear un Scene Asset y abrirlo en autoria muestra add-entity funcional
- [ ] #2 Un prefab propio creado en UI se coloca como instancia con override y revert
<!-- AC:END -->
