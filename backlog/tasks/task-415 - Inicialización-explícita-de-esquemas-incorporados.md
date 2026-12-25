---
id: TASK-415
title: Inicialización explícita de esquemas incorporados
status: In Progress
assignee: []
created_date: '2026-12-25T14:53:45Z'
updated_date: '2026-12-25T15:14:23Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:store
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 415000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Eliminar fallback silencioso de with_builtins cuando esquemas sean obligatorios; conservar error canónico.
Reserva: STORE
Referencias: crates/editor-application/src/scene_service.rs
Antecedentes: TASK-336, TASK-337
Verificación: Tests de inicialización y contrato
Sucesora residual de TASK-336, TASK-337 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Fallo de inicialización no se presenta como servicio sano.
- [ ] #2 Arranque normal y contratos CLI/MCP/SDK preservados.
- [ ] #3 Prueba negativa focal sin Bevy cuando viable.
<!-- AC:END -->
