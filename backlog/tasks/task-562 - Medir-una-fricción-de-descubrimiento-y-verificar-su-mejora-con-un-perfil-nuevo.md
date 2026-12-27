---
id: TASK-562
title: Medir una fricción de descubrimiento y verificar su mejora con un perfil nuevo
status: Done
assignee: []
created_date: '2026-12-27T08:58:18Z'
updated_date: '2026-12-27T11:20:42Z'
labels:
  - r15
  - lumi
dependencies: []
priority: medium
ordinal: 562000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-08|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-08; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-6, TASK-46, TASK-145, TASK-206, TASK-447 · GAME-01, GAME-07, GAME-09, GAME-24 Probar el ciclo completo con una necesidad concreta y un objetivo ciego. Análisis de UAT, captura en tarea y repetición independiente. - [ ] Registrar primer intento con perfil limpio, tiempo, ayudas y primer desvío. Contrastar con un segundo intento independiente y clasificar la causa. - [ ] Buscar antecedente por operación, síntoma y superficie. Con evidencia reproducible, refinar o crear una sola corrección con caso mínimo. Sin defecto, conservar resultado sin inventar tarea. - [ ] Tras corrección repetir objetivo sin dar pasos al evaluador y añadir prueba focal. Si no hay fallo natural, demostrar el flujo con una divergencia controlada etiquetada como ensayo, sin ticket ficticio. Antes y después comparables, estado de regresión, coste y decisión. Las pruebas humanas y las de agentes se inf
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Registrar primer intento con perfil limpio, tiempo, ayudas y primer desvío. Contrastar con un segundo intento independiente y clasificar la causa.
- [x] #2 Buscar antecedente por operación, síntoma y superficie. Con evidencia reproducible, refinar o crear una sola corrección con caso mínimo. Sin defecto, conservar resultado sin inventar tarea.
- [x] #3 Tras corrección repetir objetivo sin dar pasos al evaluador y añadir prueba focal. Si no hay fallo natural, demostrar el flujo con una divergencia controlada etiquetada como ensayo, sin ticket ficticio.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit aebaf40 con spec repetible en perfil fresco (2 passed). Friccion elegida: encontrar patrulla/movimiento sin conocer ids. Antes (TASK-557): 'No matches' y ~20 acciones con oraculo externo. Despues de TASK-570: 3 acciones, 1 intento, ~2.9s, con defaults del kit y la regla de nombre leida en superficie; el intento puro completa esta friccion. Tiempo 'antes' documental sin marcas: declarado, sin delta fabricado.
<!-- SECTION:FINAL_SUMMARY:END -->
