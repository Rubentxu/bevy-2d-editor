---
id: TASK-614
title: Aplicar daño una vez y explicar la causa al morir
status: To Do
assignee: []
created_date: '2026-12-27T20:15:54Z'
labels: []
dependencies:
  - TASK-613
priority: high
ordinal: 614000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-04 · Resolver daño, inmunidad si está declarada y resultado en una única fase. No crear un marcador alternativo.
health_damage, actuadores de salud y MatchOutcome
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-579, TASK-203
Caso de daño sostenido, enemigo y salida simultáneos.
Fuente: Bevy-2D-R22-Rust.zip (BR-04), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La receta health modifica el actor correcto y respeta su política de contacto mantenido.
- [ ] #2 Salud cero emite una sola derrota, incluso al coincidir con meta. Reintento restaura salud.
- [ ] #3 Inspector y agente ven el mismo motivo y tick.
<!-- AC:END -->
