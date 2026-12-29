---
id: TASK-239
title: Artefactos procedurales y límites de ejecución
status: Done
assignee: []
created_date: '2026-12-24T08:52:52Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 239000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Separar logs, resultado y artefactos; referencias con hash, tipo, tamaño, revisión; OpenSandbox obligatorio; límites de recursos y publicación atómica. Ancla: crates/editor-application/src/extension/generator/sandbox.rs Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-215. Dependencias provisionales: ninguna. [Propuesta R06 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Generador real en OpenSandbox entrega artefacto validado sin depender de stdout_tail; rechazo y cancelación no publican.
- [x] #2 Verificar aislamiento y presupuestos con pruebas defensivas autorizadas; sin fallback host; recibo atribuible.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
