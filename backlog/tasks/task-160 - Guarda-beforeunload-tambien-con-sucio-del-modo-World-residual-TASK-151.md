---
id: TASK-160
title: Guarda beforeunload tambien con sucio del modo World (residual TASK-151)
status: In Progress
assignee: []
created_date: '2026-12-16T17:22:56Z'
updated_date: '2026-12-16T17:24:59Z'
labels: []
dependencies: []
priority: medium
ordinal: 160000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-151 anadio la guarda beforeunload en App.tsx para sucio de escena (logState.dirty), assets (assetDirty) y codigo (codeDirty). El sucio del modo World vive en useWorldWorkspace/WorldWorkspace y quedo fuera de aquella whitelist: recargar con cambios World sin guardar no avisa. Extender la misma guarda a esa superficie elevando su senal de sucio a la raiz, con spec GUI analoga a task151-reload-warn.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con sucio solo del modo World, recargar la pagina muestra el aviso nativo y descartar conserva el trabajo
- [ ] #2 Sin sucio World la recarga procede sin dialogo (igual que TASK-151)
- [ ] #3 La spec task151-reload-warn sigue verde y la nueva cubre el camino World
<!-- AC:END -->
