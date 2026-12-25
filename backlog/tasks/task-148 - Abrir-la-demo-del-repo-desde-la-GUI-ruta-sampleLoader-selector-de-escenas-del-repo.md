---
id: TASK-148
title: >-
  Abrir la demo del repo desde la GUI (ruta sampleLoader + selector de escenas
  del repo)
status: Done
assignee: []
created_date: '2026-12-16T16:01:55Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - ux
  - gui
  - workflow
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 148000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: TASK-145 (Load Project falla 'project.json not found' sin selector; la demo solo abre por puente) matizado por goldfish: SI hay ruta a ejemplo (Welcome Tour > platformer-minimal via sampleLoader.ts:99 / TutorialStepper.tsx:131) que nadie abrio; para demo-plataformas el bloqueo es real. Alcance: registrar demo-plataformas como ejemplo abrible por GUI (misma via sampleLoader) y/o selector de escenas del repo; sin selector de carpetas generico. Verificar: usuario nuevo abre demo-plataformas desde la GUI sin puente y la escena carga completa.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La demo-plataformas se abre desde la GUI (ruta visible para un usuario nuevo) sin JS de puente
- [ ] #2 Captura de la escena cargada por esa ruta
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 642c0c0 + PipelineK 09617cb: registro sampleLoader (banner+File+paleta), spec GUI 18/18; captura /tmp/ux-fix-148/demo-plataformas-file-menu.png.
<!-- SECTION:NOTES:END -->
