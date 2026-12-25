---
id: TASK-143
title: Vista asset-authoring usable y prompt con mensaje en Enter vacio
status: Done
assignee: []
created_date: '2026-12-16T13:26:34Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - ux
  - gui
  - asset-authoring
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 143000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Defectos TASK-137: D137-K (media) la vista asset-authoring vive confinada en el dock derecho (~320px) con el centro vacio, cabecera concatenada ('RedoSaveBack to Scene', tabs sin respiro) y overflow horizontal interno del dock (scrollWidth 393 > clientWidth 318) (28-asset-view-level.png); navega: la cabecera del navegador repite la concatenacion F11. D137-I (baja) Enter con campo vacio en el prompt dialog no muestra el error 'Name cannot be empty.' porque el boton deshabilitado bloquea la sumision: silencio sin explicacion (03-prompt-empty-submit.png). Alcance: superficie de asset-authoring en el centro (patron portal TASK-131) o, minimo, cabecera con espaciado y sin overflow interno; navegador con acciones separadas; prompt muestra el mensaje de validacion al enviar vacio por Enter. Verificar: capturas de la vista y del prompt; specs de asset-authoring/prompt en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La vista de asset se trabaja en superficie util sin cabecera concatenada ni overflow horizontal interno
- [x] #2 Las acciones del navegador tienen separacion visual clara
- [x] #3 Enter vacio en prompt muestra el mensaje de validacion
- [x] #4 Specs afectados en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: e58b5e4.
- Verificado en captura: vista asset-authoring portada al centro (1319px, sin overflow interno), cabecera espaciada, navegador con acciones separadas, prompt con mensaje en Enter vacio.
