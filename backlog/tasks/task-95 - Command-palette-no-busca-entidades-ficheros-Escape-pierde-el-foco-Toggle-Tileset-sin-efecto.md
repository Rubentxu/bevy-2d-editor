---
id: TASK-95
title: >-
  Command palette: no busca entidades/ficheros, Escape pierde el foco, Toggle
  Tileset sin efecto
status: In Progress
assignee: []
created_date: '2026-12-14T11:26:08Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 95000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (B2, F4+F5+F6): la paleta ejecuta comandos por Ctrl+K pero no busca entidades ni ficheros (No matching commands), mientras Global Search si encuentra entidades (verificado). Escape en la paleta pierde el foco al BODY en vez de devolverlo al trigger. El comando Toggle Tileset no produce efecto visible en modo escena.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La paleta encuentra entidades (y ficheros si el contrato de busqueda lo soporta) y ejecutar el resultado navega/selecciona de verdad, demostrado por UI
- [ ] #2 Escape cierra la paleta y el foco vuelve al elemento que la abrio, sin regresion bajo carga
- [ ] #3 Toggle Tileset o produce el efecto visible prometido en modo escena o no se ofrece en ese modo (nada de comandos inertes)
<!-- AC:END -->
