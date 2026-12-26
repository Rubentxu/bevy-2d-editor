---
id: TASK-470
title: Proteger la apertura de fuentes y descartar respuestas obsoletas
status: Done
assignee: []
created_date: '2026-12-26T09:49:05Z'
updated_date: '2026-12-26T10:29:13Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies:
  - TASK-469
priority: high
type: task
ordinal: 470000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-B · TASK-28, TASK-122. CodeEditor, useCodeFiles.open y create. Reutilizar la decisión de salida de A al cambiar de fichero. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado B y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Con cambios, abrir otro fichero o crear y abrir permite guardar, descartar o cancelar. Reabrir el activo conserva el borrador
- [x] #2 Si se pide A y después B, B prevalece en ambos órdenes de respuesta. Una respuesta anterior tampoco borra un error posterior
- [x] #3 Crear correctamente y fallar al abrir conserva una causa visible y no desencadena creación duplicada
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 7f364e2 (worker: spec focal 6 passed con lecturas diferidas en ambos ordenes, regresion 469/28 verde tras rerun focal de flakes por carga paralela). Identidad de solicitud por secuencia: solo la ultima apertura aplica; borrador sucio difiere tras el dialogo existente reutilizando el save estricto de TASK-469; crear+fallo al abrir deja causa visible con una sola creacion. Cohorte domain completa no ejecutada: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
