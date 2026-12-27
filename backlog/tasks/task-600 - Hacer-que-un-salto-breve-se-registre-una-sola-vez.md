---
id: TASK-600
title: Hacer que un salto breve se registre una sola vez
status: Done
assignee: []
created_date: '2026-12-27T20:13:54Z'
updated_date: '2026-12-27T21:35:59Z'
labels: []
dependencies: []
priority: high
ordinal: 600000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-03 · Aislar captura de teclas, reloj y avance del juego. Medir antes de cambiar el integrador.
play-window.rs, preview_runtime.rs y gameplay-runtime/jump.rs
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-578, TASK-576, TASK-590
R17 · Prueba de flancos separada de colisiones. Repetir con teclado a 30, 60 y 120 Hz y paso de simulación de 100 ms.
Fuente: Bevy-2D-R22-Rust.zip (L17-03), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Inyectar una pulsación de 30 ms en seis desfases. Si se pierde, conservar el flanco hasta el siguiente paso válido. Mantener pulsado no genera saltos adicionales.
- [ ] #2 Pausa, desenfoque y reinicio descartan entradas pendientes. Un toque durante pausa no salta al volver.
- [ ] #3 Comparar centro, velocidad, suelo, semillas y resultado en tiempos comunes, tolerancia del motor. Distinguir diferencias de observación de cambios jugables.
- [ ] #4 Soltar también A/D al perder foco, pausar o salir y conservar un flanco hasta el primer paso efectivo. Verificar los dos perfiles.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El salto breve ya no se pierde ni se duplica: latch de flanco separando captura de consumo (capture_jump_edge_system por frame observa nivel/just_pressed y conserva el flanco; los sistemas de salto lo consumen y limpian solo en un paso efectivo; mantener pulsado no re-latcha; sin captura, el fallback reproduce la semántica histórica exacta). Pausa/foco/reinicio descartan entradas pendientes y sueltan A/D (+espejo WASD) en play-window y preview. Verificado supervisor: gameplay-runtime 57 lib + 35 integración verdes. Commit 00fd654 (incluye compatibilidad mínima declarada en runtime.rs). Matriz del worker: 6 desfases × 30/60/120 Hz × paso 100 ms en ambos perfiles, un solo salto; diferencias en vuelo = fase de observación (≤1 paso), idénticos tras aterrizar. NOT_RUN: foco real de winit/navegador (solo inyección headless), salto vía LogicBinding (TASK-612), gates PipelineK y suite workspace completa.
<!-- SECTION:FINAL_SUMMARY:END -->
