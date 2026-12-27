---
id: TASK-617
title: Informar del progreso real al saltar de nivel y al salir
status: To Do
assignee: []
created_date: '2026-12-27T20:16:22Z'
labels: []
dependencies: []
priority: high
ordinal: 617000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-16 · Distinguir alcanzar el final de haber completado todo. El cierre usa la ruta inicial aunque la identidad haya cambiado.
play-window.rs, título y resultado de la ventana
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-583, TASK-590
R17 · progress.patch. Comprobar logs de nivel-8 aislado y control de partida guardada.
Fuente: Bevy-2D-R22-Rust.zip (L17-16), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con --from nivel-8 y perfil vacío, ganar muestra fin del recorrido y 1/8. Nunca comunica ocho victorias.
- [ ] #2 Con siete transiciones reales y ocho victorias guardadas, pantalla y recibo dicen 8/8. R conserva el contrato de partida nueva.
- [ ] #3 Cerrar en el nivel 2 identifica la escena 2. Contrastar con progreso, HUD y guardado.
<!-- AC:END -->
