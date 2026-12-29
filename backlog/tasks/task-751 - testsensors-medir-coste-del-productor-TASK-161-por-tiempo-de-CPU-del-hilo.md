---
id: TASK-751
title: 'test(sensors): medir coste del productor TASK-161 por tiempo de CPU del hilo'
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T01:51:56Z'
updated_date: '2026-12-29T01:52:24Z'
labels:
  - quality
  - testing
dependencies: []
priority: high
ordinal: 751000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El stage editor-bevy-tests del gate Contracts falla de forma intermitente en crates/editor-bevy/src/positional_sensors.rs::tests::producer_cost_500_entities_50_bindings_under_1ms (636 passed; 1 failed) con mediana wall 1.107ms frente al presupuesto 1ms. Clasificado como defecto timing de test segun docs/testing/TEST_STRATEGY.md (Flaky test policy): el codigo del productor no cambio desde TASK-161/613; con carga del host 25-33 en 64 nucleos, ejecuciones aisladas dan medianas 683us/706us y picos 1076us con minimo 667us, porque Instant mide tiempo de pared e incluye desalojos del planificador. Remediacion: medir el coste real del codigo con tiempo de CPU del hilo (Linux clock_gettime CLOCK_THREAD_CPUTIME_ID, fallback Instant fuera de Linux) manteniendo exactamente el workload (500 entidades, 50 bindings, warmup + 21 pasadas) y el presupuesto <1ms; registrar tambien la mediana wall como diagnostico.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El test producer_cost_500_entities_50_bindings_under_1ms mide tiempo de CPU del hilo (Linux clock_gettime(CLOCK_THREAD_CPUTIME_ID); fallback Instant en otras plataformas) y mantiene el presupuesto median < 1ms con el mismo workload y muestras.
- [ ] #2 Diez ejecuciones consecutivas del test aislado bajo la carga actual del host terminan exit 0 y las medianas CPU quedan registradas.
- [ ] #3 cargo test -p editor-bevy --lib --locked pasa completo en el worktree limpio.
- [ ] #4 cargo clippy -p editor-bevy --all-targets --locked -- --cap-lints warn exit 0 sin warnings nuevos en positional_sensors.rs y rustfmt --edition 2024 --check del fichero clean.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T01:52:24Z

---

Reserva mcode-goal: fallo intermitente del gate Contracts (run 6, editor-bevy-tests) en positional_sensors::tests::producer_cost_500_entities_50_bindings_under_1ms por reloj de pared bajo contencion del host (load 25-33; aislado 683us/706us, pico 1076us, min 667us). Se corrige la medicion a tiempo de CPU del hilo conservando presupuesto y workload; worktree aislado /var/tmp/mcode-751. No duplicar.

---
<!-- COMMENTS:END -->
