---
id: TASK-435
title: Proyección de instancias observable
status: Done
assignee: []
created_date: '2026-12-25T21:08:10Z'
updated_date: '2026-12-25T21:20:53Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:projection
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 435000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Conservar causas de proyección incompleta usando diagnósticos existentes.
Reserva: projection
Referencias: crates/editor-bevy/src/instance_projection.rs
Antecedentes: TASK-411, TASK-424
Verificado al integrar: throwaway_mint presente en instance_projection.rs (relacionado con R7-F, no creada).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Distinguir referencia ausente, resolución inválida e identidad ausente
- [x] #2 Conservar entidades válidas y comportamiento visual
- [x] #3 Test focal headless y verificar consumidor de diagnósticos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: instance_projection 11/11 sobre 17c32b9. Antes las tres incompletitudes colapsaban en continue silenciosos; ahora MissingReference/InvalidResolution(detail)/MissingIdentity tipados por SpriteDiagnostics hacia warnings del inspector, entidades validas preservadas, fallback visual intacto (project_instances wrapper). throwaway_mint intacto. Render en navegador de .rpi-warnings NOT_RUN declarado (consumidor probado por codigo+test Rust).
<!-- SECTION:FINAL_SUMMARY:END -->
