---
id: TASK-597
title: Combinar dos kits que reutilizan una misma receta
status: To Do
assignee: []
created_date: '2026-12-27T20:13:28Z'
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
