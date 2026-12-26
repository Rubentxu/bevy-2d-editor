---
id: TASK-546
title: >-
  Modo compacto 800px: entrar en Codigo/odin muestra su superficie, no el canvas
  de escena
status: In Progress
assignee: []
created_date: '2026-12-26T20:39:19Z'
updated_date: '2026-12-26T20:40:45Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 546000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2 shots 28/38/39): a 800px, Tools Code Editor muestra barra CODE pero el centro sigue siendo la escena; el editor solo aparece tras pulsar a ciegas la pestana Hierarchy. El mecanismo portal existe (CodeEditor/DockLayout); falta conectar la pestana compacta al cambio de modo. Verificar tambien Logica (hipotesis no probada).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A 800px, cambiar a Codigo muestra el editor de codigo sin pasos ciegos adicionales
- [ ] #2 A 800px, cambiar a Logica muestra el grafo (o se nombra si otro mecanismo lo exige)
- [ ] #3 A 1280px sin regresion; spec focal en ambos anchos
<!-- AC:END -->
