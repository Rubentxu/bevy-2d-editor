---
id: TASK-464
title: Compartir disponibilidad y modificadores entre menú y teclado
status: In Progress
assignee: []
created_date: '2026-12-26T01:00:10Z'
updated_date: '2026-12-26T01:38:02Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:frontend
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: medium
type: task
ordinal: 464000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-F · TASK-443, TASK-446. useKeyboardShortcuts.ts:151 y editorCommands.ts:181. Confirmar política de modificadores adicionales.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ctrl+N y Ctrl+O funcionan una vez y Ctrl+Alt queda libre salvo asignación explícita
- [ ] #2 Antes de que el motor esté listo, menú y teclado respetan la misma disponibilidad
- [ ] #3 Verificar campos de texto, Play, apertura y cancelación en navegador, y corregir el comentario de foco
<!-- AC:END -->
