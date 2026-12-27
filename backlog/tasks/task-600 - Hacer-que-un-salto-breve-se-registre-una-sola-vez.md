---
id: TASK-600
title: Hacer que un salto breve se registre una sola vez
status: To Do
assignee: []
created_date: '2026-12-27T20:13:54Z'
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
