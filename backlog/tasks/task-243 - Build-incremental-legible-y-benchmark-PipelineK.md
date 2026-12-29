---
id: TASK-243
title: Build incremental legible y benchmark PipelineK
status: Done
assignee: []
created_date: '2026-12-24T08:53:20Z'
updated_date: '2026-12-25T09:19:31Z'
labels:
  - area:tooling
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 243000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extraer shell extenso a herramienta probada; conservar fingerprints Cargo y cobertura; single worker, entornos declarativos, sin GitHub Actions. Ancla: pipelines/gates/contracts.pipeline.kts Reutilizar core y Bevy; no crear motor, registro, SDK ni tracker paralelo. Una tarea por worker; respetar claims y alcance. Evidencia primaria: revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites. No reabrir Done. Paridad de interfaces aplicables y pruebas proporcionales; no certificar lo no ejecutado. Sucesora de TASK-188. Dependencias provisionales: ninguna. [Propuesta R10 del paquete bevy2d-r3-integration.zip (baseline a608ed8, verificada = HEAD al integrar); reconciliada contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Pruebas de invalidación y empaquetado detectan cambio relevante y artefacto obsoleto.
- [x] #2 Medir frío/caliente con método y baseline; pipeline legible sin comentarios multilínea.
- [x] #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente.
<!-- AC:END -->
