---
id: TASK-626
title: Aislar cada intento de juego del documento de edición
status: Done
assignee: []
created_date: '2026-12-27T20:17:46Z'
updated_date: '2026-12-27T22:33:28Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cada intento queda aislado del documento: PlaySession con fases Edit/Loading/Ready/Failed y attempt monotónico; al Enter se captura el fingerprint del SceneDocument y al terminar la carga se re-verifica (cambio → reinicio/fallo, nunca mundo mezclado); snapshot y MatchState etiquetados por intento y los resets/eventos tardíos de intentos superados se descartan; primer tick solo tras Ready; al salir se liberan entidades, buses, caché de sensores y colas. Reproducido antes (3/3 rojo): el reinicio re-fotografiaba la pose viva, Enter sin documento confirmaba Playing y el primer tick corría en el frame de Enter. Después: 3 ciclos Play/Stop con documento byte-idéntico, carga fallida con cancelación/reintento sin eventos tardíos, pausa/step sin duplicar entrada. Verificado supervisor: play_session_isolation 7/7. Commit cb8602b (3 rutas; CampaignRunner sin tocar, ya aplicaba la victoria una vez). NOT_RUN: recorrido GUI en navegador (pausa/step quedan como API Rust sin cablear al frontend), pausa del Player standalone (AC3 verificado en preview), gate integral PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
