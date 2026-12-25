---
id: TASK-131
title: >-
  Abrir el editor de logica en superficie util y arreglar filas del recipe
  picker
status: Done
assignee: []
created_date: '2026-12-16T12:41:30Z'
updated_date: '2026-12-25T09:19:22Z'
labels:
  - ux
  - gui
  - logic
  - area:frontend
  - clase:bug
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: bug
ordinal: 131000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: D2 (defecto alta) React Flow confinado a tira ~320px en dock derecho con Node Palette apelotonada y tarjeta solapando el lienzo (71-logic-blank-1920.png): editar un grafo real es inviable; D4 (defecto media) filas del recipe picker con nombre+ruta concatenados sin separador, badge built-in solapado y texto recortado (70-logic-open-1920.png, scrollWidth 370 > clientWidth 318). Alcance: superficie del logic editor (apertura en area central o modo expandido real, layout de Node Palette y tarjeta de ayuda sin solape) y filas del recipe picker (separador, badge sin solape, truncacion con elipsis). Verificar: capturas tras abrir grafo en blanco y recipe picker; edicion de un nodo viable; logic-graph-rf y specs de logica en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El grafo se edita en una superficie de ancho util (no la tira de 320px) con Node Palette legible y sin solapes
- [x] #2 Filas del recipe picker con nombre, ruta y badge separados y sin recorte
- [x] #3 Specs del logic editor en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado 8f58fa8. Verificacion visual: after-blank.png (editor en centro 1319x956, Node Palette como columna, hint fuera del lienzo) y after-recipe-picker.png (nombre+ruta+badge sin solape) inspeccionadas por el supervisor. Specs logic-graph-rf 7/7, recipe/hierarchy-logic 8/8, task81 2/2, task67 1/1 (worker).
