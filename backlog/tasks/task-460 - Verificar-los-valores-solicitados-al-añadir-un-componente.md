---
id: TASK-460
title: Verificar los valores solicitados al añadir un componente
status: Done
assignee: []
created_date: '2026-12-26T00:59:35Z'
updated_date: '2026-12-26T01:07:27Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:frontend
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: high
type: task
ordinal: 460000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-B · TASK-442, TASK-447. scene-state-controller.ts:418 y tests/course/add-component.ts:209. Diferenciar presencia y valor.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Reproducir A frente a B en Node y rechazar la discrepancia tanto por id como por local_id
- [x] #2 Aceptar valores normalizados por el esquema y tipos válidos sin campos, sin comparar valores ajenos
- [x] #3 El informe del curso exige transición, tarjeta, campo, valor y ausencia de error en el mismo resultado. Probar campo tardío y clic sin efecto
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: SCENE-OBSERVATION 148 aserciones y tsc 0 sobre b8989ee (worker: A/B reproducido antes ok:true y rechazado despues por id y local_id; Playwright 4 passed con campo tardio). Comparacion JSON-deep-equal solo sobre campos solicitados tras la normalizacion real del core (defaults/material), sin coercion ni comparar extras; veredicto unico del curso con transicion/tarjeta/campo/valor/sin-error y veto por error. Gate integral no ejecutado: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
