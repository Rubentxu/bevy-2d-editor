---
id: TASK-492
title: >-
  Preservar la última intención de edición y resolver una sola vez el diálogo de
  fuentes
status: In Progress
assignee: []
created_date: '2026-12-26T14:04:30Z'
updated_date: '2026-12-26T14:06:25Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:frontend
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 492000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
UI-R11-A/B: useCodeFiles.ts:156–188,225,295–338 y CodeEditor.tsx:306–343. Generación de petición no protege contra edición durante lectura, creación anterior y cancelación/doble click tras empezar guardado. Un token de intención y otro de borrador, comprobados al publicar; no cancelar escritura ya emitida. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-C y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A limpia, abrir B y editar A durante la lectura: conservar texto dirty y destino o pedir confirmación nueva; también ruta force.
- [ ] #2 Crear C y abrir B después: C permanece en catálogo pero no roba foco ni diagnóstico; reabrir el mismo id no comparte escritura de un borrador distinto.
- [ ] #3 Cancel/Escape durante guardado impiden continuación; doble click no crea ni navega dos veces; fallo de save conserva diálogo, texto y destino.
- [ ] #4 Demostrar promesas controladas y un recorrido real de guardado y apertura; mantener AC de TASK-469/470.
<!-- AC:END -->
