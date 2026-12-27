---
id: TASK-630
title: Navegar por menú, pausa y ajustes sin perder el nivel
status: Done
assignee: []
created_date: '2026-12-27T20:18:35Z'
updated_date: '2026-12-27T23:27:00Z'
labels: []
dependencies:
  - TASK-626
priority: high
ordinal: 630000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SES-02 · Usar estados de Bevy para fases estables y una pila de pantallas configurable. El HUD observa. Solo CampaignRunner decide el avance.
flujo declarativo, pantallas y foco
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-583, TASK-551
R20/flujo/flujo.json y test_flujo.py.
Fuente: Bevy-2D-R22-Rust.zip (SES-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Portar los seis casos R20 al producto y probar Escape, teclado y recuperación del foco.
- [ ] #2 Ajustes sobre pausa conserva el mundo congelado. HUD no intercepta el salto. Al cerrar ajustes se vuelve a pausa.
- [ ] #3 Rechazar rutas imposibles o ciclos automáticos. Una victoria repetida no avanza dos niveles.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Pila declarativa de pantallas sin perder el nivel: ScreenPhase como States de Bevy (Playing/Paused/Settings) + ScreenStack configurable por JSON con foco por frame y validación total (ciclos automáticos rechazados por DFS con ruta, destinos desconocidos, pop/push a raíz, eventos duplicados, pantallas inalcanzables); consumo en preview sobre PlaySession (Escape/flechas/Tab/Enter, estado espejado, simulación bloqueada con overlay abierto). La pila no toca generación/fase del intento ni documento y no tiene API de avance (host:<name> solo registra acción; CampaignRunner decide). Verde: seis casos R20 reconstruidos data-driven (no existían en repo ni zip) + recorrido real con ButtonInput (Escape abre pausa conservando el intento, foco con wrap, blur libera teclas conservando foco/pila); ajustes sobre pausa congela el mundo y al cerrar vuelve a pausa con foco restaurado; el HUD no intercepta el salto (tap en pausa nunca se latcha); victoria repetida avanza una vez (Advance una vez, AlreadyApplied después). Verificado supervisor: tests screen 5/5 (lib editor-bevy 542 según worker). Commit af937de. NOT_RUN: el Player play-window no consume la pila (conserva P/Escape/Q; cambiarlo era contrato fuera de reserva), verificación GUI real de menú en ventana y consumo desde frontend/WASM; gates PipelineK sobre árbol limpio.
<!-- SECTION:FINAL_SUMMARY:END -->
