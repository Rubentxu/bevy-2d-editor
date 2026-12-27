---
id: TASK-559
title: Jugar y exportar exactamente la escena creada en cada recorrido
status: In Progress
assignee: []
created_date: '2026-12-27T08:57:52Z'
updated_date: '2026-12-27T10:26:09Z'
labels:
  - r15
  - lumi
dependencies: []
priority: high
ordinal: 559000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-05|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-05; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-185, TASK-201, TASK-203, TASK-254, TASK-268, TASK-342, TASK-400 · GAME-09, GAME-16, GAME-19, GAME-21, GAME-22, GAME-23 El recorrido actual prueba piezas sobre proyectos distintos. Encadenar artefactos evita acreditar un juego diferente. Adaptación del journey, replay y exportación. Un único propietario del script compartido. - [ ] Desde cada proyecto guardar identidad, revisión y hash. Trazar conversión GUI a documento de juego y BSN por interfaces públicas. Si falta una ruta, declarar bloqueo. - [ ] En escena y BSN comprobar victoria 3/3 con meta, derrota, partida incompleta y reinicio. Capturar razones, score y entradas. Cambiar una semilla de sitio debe alterar la traza esperada. - [ ] Replay sobre el documento correcto localiza primera divergencia en entorno comparable. Rechazar evidencia de otro mundo. Una etapa necesaria NOT_RUN impide dar verde al recorrido. RESU
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde cada proyecto guardar identidad, revisión y hash. Trazar conversión GUI a documento de juego y BSN por interfaces públicas. Si falta una ruta, declarar bloqueo.
- [ ] #2 En escena y BSN comprobar victoria 3/3 con meta, derrota, partida incompleta y reinicio. Capturar razones, score y entradas. Cambiar una semilla de sitio debe alterar la traza esperada.
- [ ] #3 Replay sobre el documento correcto localiza primera divergencia en entorno comparable. Rechazar evidencia de otro mundo. Una etapa necesaria NOT_RUN impide dar verde al recorrido.
<!-- AC:END -->
