---
id: TASK-435
title: Proyección de instancias observable
status: In Progress
assignee: []
created_date: '2026-12-25T21:08:10Z'
updated_date: '2026-12-25T21:14:31Z'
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
- [ ] #1 Distinguir referencia ausente, resolución inválida e identidad ausente
- [ ] #2 Conservar entidades válidas y comportamiento visual
- [ ] #3 Test focal headless y verificar consumidor de diagnósticos
<!-- AC:END -->
