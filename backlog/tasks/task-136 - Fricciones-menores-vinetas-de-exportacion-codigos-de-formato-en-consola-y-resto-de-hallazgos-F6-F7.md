---
id: TASK-136
title: >-
  Fricciones menores: vinetas de exportacion, codigos de formato en consola y
  resto de hallazgos F6-F7
status: Done
assignee: []
created_date: '2026-12-16T12:42:05Z'
updated_date: '2026-12-25T09:19:17Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 136000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: F6 (friccion baja) vinetas de warnings del modal de exportacion despegadas de sus tarjetas, punto huerfano a la izquierda (16-export-modal-1920.png, 50-export-800.png); F7 (friccion baja) la consola muestra codigos de formato %c... y estilos CSS literales y una ruta absoluta del registro de cargo (01-initial-1920.png). Alcance: render de warnings (vineta dentro de la tarjeta) y saneamiento de mensajes de consola (interpretar o retirar codigos de formato estilo %c antes de pintar; no mostrar rutas absolutas del registro de build al usuario si es evitable). Verificar: capturas de export modal y tab Console; specs de export y consola en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Vinietas de warnings dentro de sus tarjetas en 1920 y 800
- [x] #2 La consola no muestra codigos %c ni declaraciones CSS literales
- [x] #3 Specs de exportacion y consola en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: 16a0090.
- Verificado por el supervisor: consola sin %c ni rutas absolutas (INFO bevy_winit... legible), vinetas de export dentro de tarjeta. Specs export/consola verdes (worker).
