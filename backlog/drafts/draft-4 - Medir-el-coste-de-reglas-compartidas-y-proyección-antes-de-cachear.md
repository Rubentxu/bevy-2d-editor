---
id: DRAFT-4
title: Medir el coste de reglas compartidas y proyección antes de cachear
status: Draft
assignee: []
created_date: '2026-12-27T20:19:54Z'
labels: []
dependencies: []
priority: low
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
OPT-01 · Medir por separado evaluación y proyección. Solo optimizar si el perfil identifica un coste significativo.
logic_evaluator e instance_projection
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Fuente: Bevy-2D-R22-Rust.zip (OPT-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Probar 1, 100 y 1000 actores con receta compartida y registrar percentiles y asignaciones.
- [ ] #2 Si se justifica, invalidar por versión, contenido y catálogo sin compartir el estado mutable del actor. Misma traza y deshacer intacto.
<!-- AC:END -->
