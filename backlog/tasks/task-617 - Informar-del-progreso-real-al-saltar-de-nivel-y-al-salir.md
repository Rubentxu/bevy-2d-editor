---
id: TASK-617
title: Informar del progreso real al saltar de nivel y al salir
status: Done
assignee: []
created_date: '2026-12-27T20:16:22Z'
updated_date: '2026-12-27T22:16:48Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El progreso mostrado sale ahora de las victorias realmente grabadas (runner.progress.completed_count sobre el catálogo), no de la ruta inicial: FinalReport espeja cada frame la escena viva y el RESULT de cierre usa ese espejo. Reproducido antes: --from nivel-8 con perfil vacío anunciaba CAMPAIGN_COMPLETE con 1/8, y en ventana el latch decía completed=2/2 con progreso real 1/2. Después: nivel-8 aislado → CAMPAIGN_ROUTE_END completed=1/8 (exit 0, guardado solo nivel-8); cadena completa → CAMPAIGN_COMPLETE 8/8 y reapertura lo confirma; cerrar en nivel 2 identifica la escena 2 en avance, HUD, RESULT y guardado, coherentes. Verificado supervisor: play-window 35/35. Commit 7a23e85 (solo play-window.rs). NOT_RUN: ventana GUI real con ratón/teclado (evidencia = twin headless con los mismos sistemas + binario headless real sobre el paquete de ocho niveles); semantic de R/finished de TASK-598 intacta.
<!-- SECTION:FINAL_SUMMARY:END -->
