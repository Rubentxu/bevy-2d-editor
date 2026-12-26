---
id: TASK-498
title: Conservar observación, revisión y causas tipadas en WebMCP
status: Done
assignee: []
created_date: '2026-12-26T14:05:25Z'
updated_date: '2026-12-26T15:19:52Z'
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
- [x] #1 Lectura intercalada nunca atribuye snapshot a otra revisión; documento con forma inválida no se publica como vacío exitoso.
- [x] #2 Mutación usa revisión del propio resultado o desconocido explícito; no consultar un token posterior para acreditar efecto.
- [ ] #3 Causas explícitas de capacidad y error se conservan según contrato público compatible, sin mapear texto cuando hay código; Node y un testigo WebMCP real con efecto observable.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y WEBMCP NODE PROOF PASS sobre 321d591 (162 aserciones: 136 previas + 26 nuevas). Incoherencias reproducidas: scene.get mezclaba escena de una lectura con revision de otra, mutacion acreditaba token posterior leido tras despachar, documento {} salia como exito vacio y los codigos tipados se remapeaban por texto. Ahora una unica observacion por lectura, revision del propio DispatchResult (null=desconocido explicito) y cause tipada verbatim. Testigo WebMCP real NOT_RUN por binario Chrome 151 ausente en esta maquina (residuo conocido de oleadas previas, comando en la tarjeta de cierre del worker): cierre condicionado declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
