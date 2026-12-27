---
id: TASK-557
title: Construir El despertar desde la GUI con un perfil vacío
status: Done
assignee: []
created_date: '2026-12-27T08:57:35Z'
updated_date: '2026-12-27T10:25:10Z'
labels:
  - r15
  - lumi
dependencies: []
priority: high
ordinal: 557000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-03|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-03; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-41, TASK-46, TASK-144, TASK-145, TASK-447, TASK-537, TASK-539, TASK-553 · GAME-01, GAME-02, GAME-03, GAME-05, GAME-07, GAME-08, GAME-09, GAME-10, GAME-11, GAME-16, GAME-19 Un creador debe poder construir y guardar el primer nivel usando controles visibles. Escenario del registro UAT y spec focal GUI. Único escritor del registro. - [ ] Añadir referencia en docs/uat/scenarios.yaml siguiendo TASK-46. Primer intento sin guía, luego repetición asistida separada. No montar ejemplos ni escribir con el puente. - [ ] Crear actor, tres plataformas, tres semillas, enemigo y meta. Jugar, guardar y reabrir. Verificar identidad y estado tras cancelar una acción. - [ ] Documentar primer bloqueo con control buscado, resultado y evidencia. El escenario completo solo pasa si se consigue el objetivo, aunque haya un atajo técnico. Playwright de GUI con aserciones L9, teclado y walkthrough
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Añadir referencia en docs/uat/scenarios.yaml siguiendo TASK-46. Primer intento sin guía, luego repetición asistida separada. No montar ejemplos ni escribir con el puente.
- [ ] #2 Crear actor, tres plataformas, tres semillas, enemigo y meta. Jugar, guardar y reabrir. Verificar identidad y estado tras cancelar una acción.
- [x] #3 Documentar primer bloqueo con control buscado, resultado y evidencia. El escenario completo solo pasa si se consigue el objetivo, aunque haya un atajo técnico.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico el cierre condicionado: commit 1589bd9. El escenario completo NO pasa en intento puro: buscar 'patrol' en Add Component da 'No matches' (catalogo vacio = solo editor.*; sin recetas de patrulla/moneda en el picker). La repeticion asistida construyo el nivel y patrullo, pero sin superficie de victoria/derrota, reinicio roto (reanuda en posicion final, no respawn) y coleccion 3/3 NOT_RUN (conduccion headless no distinguida). Guardar/reabrir codificado sin corrida verde en la cola. Referencia UAT-SHARED-003 anadida. Huecos convertidos en propuestas derivadas.
<!-- SECTION:FINAL_SUMMARY:END -->
