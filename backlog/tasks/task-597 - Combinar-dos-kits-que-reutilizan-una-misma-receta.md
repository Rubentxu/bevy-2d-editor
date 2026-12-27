---
id: TASK-597
title: Combinar dos kits que reutilizan una misma receta
status: Done
assignee: []
created_date: '2026-12-27T20:13:28Z'
updated_date: '2026-12-27T20:55:58Z'
labels: []
dependencies: []
priority: medium
ordinal: 597000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
KIT-02 · Caracterizar primero dos importaciones compatibles. Separar consumo de publicación solo si el conflicto se confirma.
design_lens, kit manifest y gallery
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-182, TASK-232, TASK-255
contratos/ensayo.sh y segundo kit mínimo.
Fuente: Bevy-2D-R22-Rust.zip (KIT-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Dos importaciones compatibles resuelven una misma receta. Dos definiciones incompatibles explican el conflicto y no escriben cambios parciales.
- [ ] #2 Versiones históricas se siguen leyendo. Una galería sin sus dependencias informa de lo que falta.
- [ ] #3 Retirar un kit mantiene dependencias de otros consumidores y respeta cambios manuales.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
find_kit_conflicts separa consumo de publicación: dos kits consumiendo la misma receta builtin (platformer_jump) ya no colisionan; receta no-builtin compartida sigue conflicto tipado. uninstall_kit rechaza retirar kit con dependientes (nombra, no borra). Caso examples/kits-combinados: dos kits + galería con dependencia fantasma bloqueada por nombre; instancias por tick independientes (A apex 145.50, B 281.83; mutar A 650→1100→423.00 sin tocar bytes ni ápice de B); play-scene --trace real coincide; edición manual intacta tras retirar uno. Verificado supervisor: tests del ejemplo 2/2. Commit 363c349.
<!-- SECTION:FINAL_SUMMARY:END -->
