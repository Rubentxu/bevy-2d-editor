---
id: TASK-518
title: Unificar borrador de fuentes y diagnósticos asíncronos del archivo activo
status: Done
assignee: []
created_date: '2026-12-26T18:07:27Z'
updated_date: '2026-12-26T19:54:50Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:frontend
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: medium
type: task
ordinal: 518000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
useCodeFiles.ts:234–243,271–282,425–447 mezcla ref y estado de render para capturar contenido/identidad; resultado tardío de delete no verifica intención. Caracterizar primero save y delete, definir orden de IO; extender code-file-intent sin introducir store global. La política de reelección del archivo activo es una decisión de UX, no bug confirmado. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-O y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Guardar en el mismo tick que editar compara identidad, texto enviado y texto confirmado; borrador posterior sigue dirty.
- [x] #2 Respuesta delete antigua no borra el diagnóstico de apertura nueva; orden save/delete del mismo id es explícito y no recrea un archivo por accidente.
- [x] #3 Política de click en A mientras B abre está definida y probada; ampliar prueba de intent existente, con testigo focal cuando haga falta.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y quick proofs en verde sobre c17004f. Sonda reproducida: un borrado tardio limpiaba el diagnostico mas nuevo, y el fallo de un guardado de otro fichero se publicaba sobre el activo. Una sola identidad de borrador activo gobierna texto, dirty y diagnosticos async; lo tardio de otro borrador se descarta.
<!-- SECTION:FINAL_SUMMARY:END -->
