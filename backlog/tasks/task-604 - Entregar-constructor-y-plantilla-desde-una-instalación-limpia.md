---
id: TASK-604
title: Entregar constructor y plantilla desde una instalación limpia
status: Done
assignee: []
created_date: '2026-12-27T20:14:28Z'
updated_date: '2026-12-27T21:47:22Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Instalación limpia con lista única de componentes (scripts/distribution-components.sh vendorizada en el payload; paridad verificada entre package-release, install-user y launcher): el tarball nativo lleva editor-build-cli + play-window (10 binarios) con name/version/role/bytes/sha256 en el manifiesto, sección player_template y sonda --campaign sobre los bytes staged (si falla, el packaging falla). Precedencia de plantilla: --template > BEVY2D_PLAYER_TEMPLATE > play-window junto al editor-build-cli instalado > rutas Cargo; lo explícito nunca se sobrescribe y sin candidato el launcher declara el componente que falta y cómo obtenerlo. Verificado supervisor: test-clean-install-consumer-604 PASS=50 FAIL=0 (HOME temporal, PATH sin cargo, cwd fuera del checkout; plan/build/play/status/stop/export/verify OK; update+rollback conservan la partida byte a byte). Commit 1161f2f. Condiciones: (a) editor-build-cli plan directo sin --template ni env sigue missing_template (execute_plan no consulta env/hermano; capa crates, fuera de reserva — el usuario queda cubierto por bevy2d plan); (b) fixture de test-release-candidate-identity copia 8 marcadores y necesita los nuevos (sucesora de inventario); (c) build-baseline.sh/check-abi.sh siguen con 8 binarios por extender por su propietario. NOT_RUN: ventana real del template sin DISPLAY (headless + --campaign como evidencia), sonda de campaña en cross-build.
<!-- SECTION:FINAL_SUMMARY:END -->
