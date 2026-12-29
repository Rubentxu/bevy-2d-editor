---
id: TASK-756
title: 'test(sensors): evaluar coste del productor con minimo CPU de 51 pasadas'
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T04:22:06Z'
updated_date: '2026-12-29T04:27:34Z'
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
- [x] #1 producer_cost_500_entities_50_bindings_under_1ms mantiene workload 500/50, warmup y umbral <1ms pero asserta sobre el minimo de CPU de hilo de 51 pasadas (documentado en comentario: min estima coste intrinseco, mediana/wall diagnosticos), conservando asserts de muestra positiva y acc finita.
- [x] #2 10/10 ejecuciones aisladas del test con cargo test -p editor-bevy --lib producer_cost_500_entities_50_bindings_under_1ms --locked pasan exit 0 bajo la carga actual del host; cargo test -p editor-bevy --lib --locked pasa completo (637 passed, 1 ignored).
- [x] #3 Prueba de discriminacion: con umbral temporal por debajo del minimo observado (p. ej. 300us) el test falla y se revierte byte-identico; rustfmt --edition 2024 --check de positional_sensors.rs clean y clippy -p editor-bevy --lib --locked -- --cap-lints warn sin warnings nuevos en positional_sensors.rs; produccion sin cambios.
- [x] #4 Evidencia registrada en Backlog y cambios integrados y publicados en origin/main.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-756 (gate Contracts run 11, revision 3ebaead, editor-bevy-tests lib: producer_cost_500_entities_50_bindings_under_1ms fallo con TASK161_COST cpu_median=1.17946ms cpu_min=681.93us wall_median=1.191283ms bajo carga del host 16-20, tras bajar a 2.7 al lanzar el run). El binario directo de la misma revision dio cpu_min 646-678us y cpu_median 676-699us: coste intrinseco del productor sin cambios (~0.68ms); TASK-751 medía CPU del hilo pero evaluaba la mediana, que la contencion de co-tenants (SMT/cache/memoria) infla. Remediacion en commit d574f46 (worker 8149692): workload 500 candidatos/50 owners y umbral <1ms intactos; 51 pasadas (SAMPLES=51) en lugar de 21; el presupuesto se evalua sobre cpu_min (la contencion solo puede anadir tiempo; el minimo estima el coste intrinseco y una regresion real tambien lo eleva), mediana y wall_median quedan como diagnostico impresas en TASK161_COST; se conservan asserts cpu_min > 0 y acc finita; comentario doc actualizado con la evidencia y la politica flaky (docs/testing/TEST_STRATEGY.md). Verificacion en /var/tmp/mcode-756 (cargo real, PATH sin shims .minimax, TMPDIR=/var/tmp/mcode-verify-tmp, CARGO_TARGET_DIR calido, . tools/alsa-prelude.sh): 10/10 ejecuciones focalizadas exit 0 con cpu_min 626.413-671.13us y cpu_median 635.543-682.443us (acc=259085.11 identico); cargo test -p editor-bevy --lib --locked -> 637 passed, 0 failed, 1 ignored exit 0; rustfmt --edition 2024 --check de positional_sensors.rs exit 0; cargo clippy -p editor-bevy --lib --locked -- --cap-lints warn exit 0 con 305 warnings preexistentes del crate y solo L594/L702 preexistentes en positional_sensors.rs (ninguno nuevo; L1246 de TASK-751 ya no aparece); discriminacion con umbral temporal 300us -> exit 101 con mensaje de presupuesto (min 625.346us) y fichero restaurado byte-identico (sha256 b34d5668...); git status solo el fichero del test; produccion sin cambios. Logs: /var/tmp/mcode-verify-tmp/t756-test.log, t756-clippy.log. Siguiente paso: relanzar gate Contracts completo sobre la revision integrada.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T04:22:22Z

---

Reserva mcode-goal: gate Contracts run 11 fallo en editor-bevy-tests lib por producer_cost_500_entities_50_bindings_under_1ms con cpu_median 1.179ms y cpu_min 681.93us bajo carga 16-20; coste intrinseco actual 646-678us. Se evalua el presupuesto <1ms sobre el minimo de CPU de 51 pasadas (mediana como diagnostico), sin cambiar workload ni umbral; worktree aislado /var/tmp/mcode-756. No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El presupuesto <1ms del productor de sensores se evalua ahora sobre el minimo de CPU de hilo de 51 pasadas (mismo workload 500/50, mediana y wall como diagnostico), eliminando la sensibilidad a contencion de co-tenants; 10/10 verdes (min 626-671us), lib 637 passed, rustfmt/clippy limpios y discriminacion verificada; integrado en main d574f46 y pendiente de gate Contracts completo.
<!-- SECTION:FINAL_SUMMARY:END -->
