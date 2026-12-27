---
id: TASK-604
title: Entregar constructor y plantilla desde una instalación limpia
status: To Do
assignee: []
created_date: '2026-12-27T20:14:28Z'
labels: []
dependencies: []
priority: high
ordinal: 604000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-07 · Compartir una lista de componentes de distribución. Resolver la plantilla junto al binario instalado, respetando la precedencia explícita.
package-release.sh, install-user.sh, bevy2d-launcher.sh y prueba de consumo
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-580, TASK-587, TASK-582
R17 · game_build.rs 216–236. Probar con HOME temporal, PATH mínimo y sin checkout.
Fuente: Bevy-2D-R22-Rust.zip (L17-07), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La instalación Linux contiene editor-build-cli y un play-window compatible con campaña, o declara con precisión el componente que falta y cómo obtenerlo.
- [ ] #2 Plan, Build, Play, estado, Stop, Export y Verify funcionan sin Cargo ni scripts del repositorio.
- [ ] #3 El manifiesto declara versiones y huellas. Actualizar y volver a la versión anterior conserva partidas.
<!-- AC:END -->
