---
id: TASK-160
title: Guarda beforeunload tambien con sucio del modo World (residual TASK-151)
status: Done
assignee: []
created_date: '2026-12-16T17:22:56Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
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

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 932cfc4 + cableado PipelineK: la guarda beforeunload de TASK-151 ahora incluye worldDirty (isDirty de useWorldWorkspace publicado en external store del modulo y suscrito en App.tsx con useSyncExternalStore; mismo handler y bypass). Specs verdes SOLO: task160 (dIALOG beforeunload dismiss, nivel anadido por GUI, escena guardada: unico sucio World) y task151 regresion. Captura /tmp/ux-fix-160/01 verificada ('Unsaved changes' World con escena limpia). Desviactes: sin callback por props (exigia AppShell fuera de whitelist); fixture de asset por bridge (precedente TASK-83), trabajo World por GUI real.
<!-- SECTION:NOTES:END -->
