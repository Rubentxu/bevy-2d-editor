---
id: TASK-204
title: >-
  Cierre de verificación R2: OpenSandbox real, gate PipelineK quick y preview
  GUI
status: Done
assignee: []
created_date: '2026-12-23T20:40:38Z'
updated_date: '2026-12-25T09:19:31Z'
labels:
  - area:tooling
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 204000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-202 (B16): tres NOT_RUN de entorno del Release Gate R2. (1) Criterio 3: ningún servidor OpenSandbox responde en esta máquina (puertos 18089/18099/18195 sin servicio, docker vacío), la evidencia de TASK-189 no es reproducible aquí. (2) Criterio 11: no existe pipeline quick en PipelineK; orphans y validate pasan pero el gate completo no se ejecutó. (3) Criterio 9: sin navegador para la preview GUI wasm (la carga nativa por SDK sí está probada). Además: discrepancia de stamp WASM detectada en TASK-202 (empaquetado b2dd742 vs cargo ee2c676). Cerrar lo cerrable con evidencia primaria; lo irreproducible en este entorno queda NOT_RUN justificado, nunca PASS por fe.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Test focal code_mode ejecutado contra un OpenSandbox real en esta máquina con evidencia, o NOT_RUN con la causa exacta de irreproducibilidad
- [ ] #2 Existe pipeline quick en PipelineK, ejecutado con recursos acotados vía bld, con tiempos medidos frente al objetivo de 60 s
- [ ] #3 Intento de preview GUI wasm de Forest Adventure con el navegador del entorno, o NOT_RUN con evidencia de su ausencia
- [ ] #4 Stamp WASM empaquetado alineado con la revisión actual mediante el pipeline existente, o discrepancia corregida/documentada
<!-- AC:END -->
