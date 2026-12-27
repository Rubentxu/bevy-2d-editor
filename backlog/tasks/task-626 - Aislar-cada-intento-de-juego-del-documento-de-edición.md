---
id: TASK-626
title: Aislar cada intento de juego del documento de edición
status: To Do
assignee: []
created_date: '2026-12-27T20:17:46Z'
labels: []
dependencies:
  - TASK-610
  - TASK-600
priority: high
ordinal: 626000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SES-01 · Separar documento, sesión, intento y progreso. Resolver recursos antes de confirmar ready y descartar respuestas de intentos antiguos.
PlayMode, carga de escena, MatchState y CampaignRunner
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-203, TASK-583, TASK-576
R20/flujo y comprobación con dos proyectos.
Fuente: Bevy-2D-R22-Rust.zip (SES-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Play, Stop y reinicio repetidos mantienen el documento y los ajustes aceptados explícitamente.
- [ ] #2 Una carga fallida permite cancelar o reintentar sin eventos tardíos. Al salir se liberan entidades y suscripciones.
- [ ] #3 El primer tick solo ocurre tras ready. Pausa y avance de un paso no duplican la entrada.
<!-- AC:END -->
