---
id: TASK-460
title: Verificar los valores solicitados al añadir un componente
status: In Progress
assignee: []
created_date: '2026-12-26T00:59:35Z'
updated_date: '2026-12-26T01:01:50Z'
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
- [ ] #1 Reproducir A frente a B en Node y rechazar la discrepancia tanto por id como por local_id
- [ ] #2 Aceptar valores normalizados por el esquema y tipos válidos sin campos, sin comparar valores ajenos
- [ ] #3 El informe del curso exige transición, tarjeta, campo, valor y ausencia de error en el mismo resultado. Probar campo tardío y clic sin efecto
<!-- AC:END -->
