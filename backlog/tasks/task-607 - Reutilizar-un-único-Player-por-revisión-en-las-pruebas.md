---
id: TASK-607
title: Reutilizar un único Player por revisión en las pruebas
status: Done
assignee: []
created_date: '2026-12-27T20:14:54Z'
updated_date: '2026-12-27T21:21:29Z'
labels: []
dependencies: []
priority: medium
ordinal: 607000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-10 · Separar contratos TS, física sin pantalla y prueba gráfica final. Elegir la plantilla antes de solicitar una compilación.
tools/pipeline-inventory y scripts/build-game.sh
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-592, TASK-585, TASK-590
R17 · Contrastar selección focal y suite completa. El wrapper comprueba release antes de procesar --template.
Fuente: Bevy-2D-R22-Rust.zip (L17-10), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un --template válido no compila release adicional. Una plantilla no compatible se detecta antes de empaquetar.
- [ ] #2 Cambiar texto dispara prueba del diálogo. Cambiar física dispara los ocho diferenciales y los controles históricos. Modificar entrega ejecuta exportación limpia.
- [ ] #3 Registrar tiempo de cola, compilación y prueba por separado. Ante selección incierta ampliar cobertura. Conservar prueba integral al publicar.
- [ ] #4 Resolver plantilla explícita antes de Cargo. Comparar constructor sin defaults con el actual mediante comparar.sh y CI en instalación limpia.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Selección focal por tipo de cambio y plantilla antes de Cargo: build-game.sh resuelve --template/BEVY2D_PLAYER_TEMPLATE y sonda la plantilla (ejecutable + --help = play-window) antes de cualquier invocación a Cargo — explícita válida: 0 compilaciones release (antes 1 inútil + exit 2); incompatible: exit 2 antes de empaquetar; solo la default ausente compila una vez. Lanes verificadas contra cargo metadata: texto→contratos de localización sin pantalla + spec de diálogo; física→8 diferenciales + contrato + históricos; entrega→game_build/game_plan (exportación limpia); superficie desconocida ⇒ suite completa con razón (nunca estrecha en silencio). Tiempos queue/compile/test separados en el plan y en la salida del wrapper. Verificado supervisor: inventario 99/101 (7 tests TASK-607 nuevos verdes; los 2 rojos son huérfanos preexistentes task595/task619 para la sucesora de inventario). Commit 6adb759. NOT_RUN: ejecución real de las lanes (el selector emite el plan; metadata y --list reales sí verificados) y CI en instalación limpia (comparar.sh local: identity-match, compile 290s).
<!-- SECTION:FINAL_SUMMARY:END -->
