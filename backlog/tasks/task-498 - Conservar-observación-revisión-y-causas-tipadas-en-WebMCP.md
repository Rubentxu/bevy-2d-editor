---
id: TASK-498
title: Conservar observación, revisión y causas tipadas en WebMCP
status: In Progress
assignee: []
created_date: '2026-12-26T14:05:25Z'
updated_date: '2026-12-26T15:15:20Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:frontend
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 498000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Anexo webmcp: webmcp-adapter.ts:165–185,275–284,339–345,375–423 frente a EditorGateway.ts:63–103,495–513. Sonda Node reproduce escena A con revisión B, revisión de mutación ajena, documento malformado y código explícito perdido. Consumir observeSceneSnapshot y DispatchResult, no duplicar lógica. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-I y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Lectura intercalada nunca atribuye snapshot a otra revisión; documento con forma inválida no se publica como vacío exitoso.
- [ ] #2 Mutación usa revisión del propio resultado o desconocido explícito; no consultar un token posterior para acreditar efecto.
- [ ] #3 Causas explícitas de capacidad y error se conservan según contrato público compatible, sin mapear texto cuando hay código; Node y un testigo WebMCP real con efecto observable.
<!-- AC:END -->
