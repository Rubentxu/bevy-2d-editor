---
id: TASK-756
title: 'test(sensors): evaluar coste del productor con minimo CPU de 51 pasadas'
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T04:22:06Z'
updated_date: '2026-12-29T04:22:23Z'
labels:
  - quality
  - testing
dependencies: []
priority: high
ordinal: 756000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El gate Contracts run 11 (revision 3ebaead) fallo en editor-bevy-tests lib en positional_sensors::tests::producer_cost_500_entities_50_bindings_under_1ms con TASK161_COST cpu_median=1.17946ms cpu_min=681.93us wall_median=1.191283ms bajo carga del host 16-20. El binario directo sobre la misma revision da cpu_min 646-678us y cpu_median 676-699us, confirmando que el coste intrinseco del productor no cambio (~0.68ms, margen ~32%). TASK-751 midio en CPU del hilo pero evaluo la mediana; la contencion de co-tenants (SMT/cache/memoria) infla la mediana aunque el codigo sea el mismo. Remediacion: mantener workload (500 candidatos, 50 owners) y presupuesto <1ms, pero estimar el coste con el minimo de CPU de hilo sobre 51 pasadas (la contencion solo puede anadir tiempo; el minimo estima el coste intrinseco y una regresion real lo eleva), manteniendo mediana/min/wall como diagnostico y assert de muestra positiva y acc finita. Sin rebajar el umbral ni tocar produccion.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 producer_cost_500_entities_50_bindings_under_1ms mantiene workload 500/50, warmup y umbral <1ms pero asserta sobre el minimo de CPU de hilo de 51 pasadas (documentado en comentario: min estima coste intrinseco, mediana/wall diagnosticos), conservando asserts de muestra positiva y acc finita.
- [ ] #2 10/10 ejecuciones aisladas del test con cargo test -p editor-bevy --lib producer_cost_500_entities_50_bindings_under_1ms --locked pasan exit 0 bajo la carga actual del host; cargo test -p editor-bevy --lib --locked pasa completo (637 passed, 1 ignored).
- [ ] #3 Prueba de discriminacion: con umbral temporal por debajo del minimo observado (p. ej. 300us) el test falla y se revierte byte-identico; rustfmt --edition 2024 --check de positional_sensors.rs clean y clippy -p editor-bevy --lib --locked -- --cap-lints warn sin warnings nuevos en positional_sensors.rs; produccion sin cambios.
- [ ] #4 Evidencia registrada en Backlog y cambios integrados y publicados en origin/main.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T04:22:22Z

---

Reserva mcode-goal: gate Contracts run 11 fallo en editor-bevy-tests lib por producer_cost_500_entities_50_bindings_under_1ms con cpu_median 1.179ms y cpu_min 681.93us bajo carga 16-20; coste intrinseco actual 646-678us. Se evalua el presupuesto <1ms sobre el minimo de CPU de 51 pasadas (mediana como diagnostico), sin cambiar workload ni umbral; worktree aislado /var/tmp/mcode-756. No duplicar.

---
<!-- COMMENTS:END -->
