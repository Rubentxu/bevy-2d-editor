---
id: TASK-138
title: >-
  Guard de cambios sin guardar: Discard real, renombre al guardar e indicadores
  de sucio coherentes
status: Done
assignee: []
created_date: '2026-12-16T13:26:03Z'
updated_date: '2026-12-25T09:19:17Z'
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
ordinal: 138000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Defectos TASK-137 (informe /tmp/ux-audit-137/informe.md S2.1): D137-A (media) Discard al cambiar de escena no descarta — los edits vuelven al regresar (quedan en el registry de sesion del backend); D137-B (media) guardar desde el guard renombra la escena a Default Scene perdiendo el nombre (el modal Save Scene si lo conserva); D137-C (baja) indicadores de sucio contradictorios entre punto de pestana (backend) y punto de la barra de modo (logState). Alcance: semantica del UnsavedChangesDialog + persistencia de sesion + indicadores. Criterio: Discard debe descartar de verdad los edits no guardados (o, si la arquitectura de sesion lo impide, el boton se renombra a lo que realmente hace y se documenta en la tarea con evidencia — preferible discard real). Guardar desde el guard conserva el nombre de la escena. Un solo indicador de sucio coherente en pestana y barra de modo. Verificar recorridos completos por UI con capturas y specs de escenas/guard en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Discard elimina los edits posteriores al ultimo guardado (al volver, la jerarquia coincide con lo guardado)
- [x] #2 Guardar desde el guard conserva el nombre de la escena
- [x] #3 Pestana y barra de modo coinciden en el estado sucio en todo el recorrido
- [x] #4 Specs de escenas/guard en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: 1245c84 + cableado pipeline.
- Baseline por escena en registry; Discard revierte de verdad (verificado en captura 05 y spec nuevo task138-unsaved-guard verde en arbol fusionado con WASM reconstruido — el primer fallo en integracion era WASM obsoleto del checkout, no regresion de fusion). cargo editor-model/bevy verde.
