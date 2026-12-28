---
id: TASK-677
title: Distinguir declaración de materialización en instancias de escena
status: Done
assignee: []
created_date: '2026-12-28T12:40:40Z'
updated_date: '2026-12-28T13:13:01Z'
labels:
  - r25
  - r25-07
  - runtime-instancias
dependencies: []
priority: medium
ordinal: 677000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-07 · crates/editor-bevy/src/runtime_service.rs:1150-1221 enumera instancias declaradas y crea un asset plano con capas y relaciones vacías; la lista initial_layers se deriva del vector vacío. Distinguir declaración y materialización.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Declaración y materialización de instancias quedan distinguidas y se reutiliza la proyección jugable existente cuando está disponible.
- [x] #2 Caso con una instancia anidada, escenario plano de control y diagnóstico explícito si una construcción no se admite; nunca se anuncian capas resueltas sin observar el mundo.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Declaración (declared_instances) separada de materialización: se reutiliza project_instances_with_diagnostics de preview, solo se anuncia materializada lo observado en tick 0, diagnósticos tipados para no admitidas y layers solo observados. Evidencia: runtime_inspect627 -> 25 passed reverificado (3 casos task677: anidada, control plano, no admitidas). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
