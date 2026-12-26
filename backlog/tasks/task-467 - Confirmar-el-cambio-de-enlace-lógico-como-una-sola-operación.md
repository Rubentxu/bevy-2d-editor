---
id: TASK-467
title: Confirmar el cambio de enlace lógico como una sola operación
status: In Progress
assignee: []
created_date: '2026-12-26T01:00:34Z'
updated_date: '2026-12-26T02:23:15Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:inspector
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: medium
type: task
ordinal: 467000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-I · TASK-73, TASK-442. InspectorPanel.tsx:1740–1758. Separar decisión del inspector y ejecución en el dominio existente.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Caracterizar el enlace inicial vacío, el completo y la actualización de versión
- [ ] #2 Simular error entre retirada y alta, preservando el enlace anterior y comunicando el fallo
- [ ] #3 Un cambio confirmado produce un resultado y un deshacer restaura el estado anterior sin duplicar componentes
<!-- AC:END -->
