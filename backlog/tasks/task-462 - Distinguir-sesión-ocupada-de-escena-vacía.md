---
id: TASK-462
title: Distinguir sesión ocupada de escena vacía
status: In Progress
assignee: []
created_date: '2026-12-26T00:59:54Z'
updated_date: '2026-12-26T01:16:01Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:session
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: high
type: task
ordinal: 462000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-D · TASK-438, TASK-439. scene_session.rs:301 y ports_bridge.rs:97. Reutilizar el acceso tipado.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Separar ausencia, contención, fallo de bloqueo y lectura válida con pruebas Rust
- [ ] #2 La vista conserva el último documento durante contención e informa del fallo persistente
- [ ] #3 La recuperación publica una pareja coherente sin mezclar revisiones ni romper la ruta antigua
<!-- AC:END -->
