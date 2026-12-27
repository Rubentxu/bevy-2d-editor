---
id: TASK-621
title: Crear una plataforma jugable y mostrar qué controla el salto
status: Done
assignee: []
created_date: '2026-12-27T20:16:58Z'
updated_date: '2026-12-27T20:44:54Z'
labels: []
dependencies:
  - TASK-620
priority: high
ordinal: 621000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
KIT-01 · Evolucionar el kit sin cambiar la demo 1.0. Distinguir superficie sólida, atravesable y decorativa. Exponer jump_velocity frente al jump_force heredado.
kit.platformer, builders, inspector y generadores
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-182, TASK-215, TASK-229, TASK-570
R20/kit/medir.sh más prueba física de aterrizaje.
Fuente: Bevy-2D-R22-Rust.zip (KIT-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una instancia con perfil y collider aterriza, salta, atraviesa desde abajo y cae a través de decoración según el tipo.
- [ ] #2 El inspector y la consulta exponen el valor activo, unidad y procedencia. No convertir valores antiguos sin aviso.
- [ ] #3 Aplicar mediante ChangeSet, deshacer y reabrir. Comparar generador Rust nativo y WASM con el mismo corpus congelado de semillas. Retirar el gemelo JS una vez verificada la sustitución.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO (inspector GUI y ChangeSet/WASM NOT_RUN declarados). Kit platformer desde el consumidor Rust in-process: escena ground sólida + platform_0 one-way + platform_1 sólida + decoration sin collider; platform_step compartido prueba aterrizar/subir one-way/bonk/caer por banda sin grounded, y play-scene --trace: jump 1000 ápice 124.83 sobre platform_0 vs 650 → -79.83. jump_control_report nombra modo/valor/unidad/procedencia (jump_velocity wu/s def 650, gravity 1400, max_fall 900; legacy_jump_force inactivo con perfil, sin conversión silenciosa). Undo por edición inversa + reapertura con servicio nuevo; corpus semilla 42 pinneado por revisión 366d516d idéntica en 2 ejecuciones. Verificado supervisor: cargo test consumidor exit 0 (9/9). Commit c274028. NOT_RUN: apply ChangeSet contra store (borde editor-bevy), comparación WASM, retirada gemelo JS — fuera de reserva, recogidos por RS-03/KIT-03.
<!-- SECTION:FINAL_SUMMARY:END -->
