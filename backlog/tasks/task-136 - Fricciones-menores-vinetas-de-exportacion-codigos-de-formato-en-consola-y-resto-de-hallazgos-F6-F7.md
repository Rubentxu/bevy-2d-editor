---
id: TASK-136
title: >-
  Fricciones menores: vinetas de exportacion, codigos de formato en consola y
  resto de hallazgos F6-F7
status: In Progress
assignee: []
created_date: '2026-12-16T12:42:05Z'
updated_date: '2026-12-16T13:01:04Z'
labels:
  - ux
  - gui
dependencies: []
priority: low
ordinal: 136000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: F6 (friccion baja) vinetas de warnings del modal de exportacion despegadas de sus tarjetas, punto huerfano a la izquierda (16-export-modal-1920.png, 50-export-800.png); F7 (friccion baja) la consola muestra codigos de formato %c... y estilos CSS literales y una ruta absoluta del registro de cargo (01-initial-1920.png). Alcance: render de warnings (vineta dentro de la tarjeta) y saneamiento de mensajes de consola (interpretar o retirar codigos de formato estilo %c antes de pintar; no mostrar rutas absolutas del registro de build al usuario si es evitable). Verificar: capturas de export modal y tab Console; specs de export y consola en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Vinietas de warnings dentro de sus tarjetas en 1920 y 800
- [ ] #2 La consola no muestra codigos %c ni declaraciones CSS literales
- [ ] #3 Specs de exportacion y consola en verde
<!-- AC:END -->
