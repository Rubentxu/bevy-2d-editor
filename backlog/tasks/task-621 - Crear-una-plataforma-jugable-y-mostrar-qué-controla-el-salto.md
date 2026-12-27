---
id: TASK-621
title: Crear una plataforma jugable y mostrar qué controla el salto
status: To Do
assignee: []
created_date: '2026-12-27T20:16:58Z'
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
