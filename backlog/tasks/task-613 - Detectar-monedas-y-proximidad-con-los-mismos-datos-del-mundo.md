---
id: TASK-613
title: Detectar monedas y proximidad con los mismos datos del mundo
status: To Do
assignee: []
created_date: '2026-12-27T20:15:46Z'
labels: []
dependencies:
  - TASK-612
priority: high
ordinal: 613000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-03 · Dar a las recetas coin y proximity las posiciones y límites correctos por paso. Mantener etiquetas antiguas con resolución explícita y avisar de ambigüedad.
sensores espaciales, instantánea por paso y señales
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-579, TASK-229
Fixtures de las recetas y replay de cruce rápido.
Fuente: Bevy-2D-R22-Rust.zip (BR-03), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Probar fuera, borde, dentro y salida con ambas recetas en los tres destinos.
- [ ] #2 Registrar actor, emisor y tick. Una activación de moneda no suma dos veces al convivir con Pickup.
- [ ] #3 Mantener el contrato de proximidad existente y señalar objetivos ambiguos de forma reproducible.
<!-- AC:END -->
