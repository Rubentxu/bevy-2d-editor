---
id: TASK-527
title: Consumir el SDK TypeScript empaquetado con binarios compatibles
status: In Progress
assignee: []
created_date: '2026-12-26T20:36:07Z'
updated_date: '2026-12-27T07:54:35Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: medium
ordinal: 527000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-08] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-08). **Acción:** create · **Prioridad:** medium · **Oleada:** 2 TASK-316 ya creó @bevy2d/editor-sdk, falta su distribución consumible. Reutilizar paquete existente y lock del frontend; no añadir otro SDK, binarios a npm ni postinstall de red.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 [ ] Pipeline produce una vez el .tgz desde dependencias bloqueadas, incluye licencia y exports/types existentes y lo añade al manifiesto de candidato como asset; no rebuild al publicar.
- [ ] #2 [ ] En proyecto Node aislado instalado desde .tgz, importan los cuatro entrypoints; transportes reciben rutas explícitas o resolución documentada al bin local, detectan incompatibilidad de versión/pro
- [ ] #3 [ ] Completar sesión real con CLI, persistente y MCP según capacidades; proceso hijo se termina sin fuga y errores no se hacen éxito. Reusar journeys previos.
- [ ] #4 [ ] Publicación npm y dist-tags latest/next únicamente cuando scope, token/publisher y permisos se confirmen. Si no, el tgz instalado funciona y registro remoto queda NOT_RUN; no inventar soporte de O
<!-- AC:END -->
