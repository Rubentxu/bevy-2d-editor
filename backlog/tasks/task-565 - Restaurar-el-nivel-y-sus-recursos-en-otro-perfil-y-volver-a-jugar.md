---
id: TASK-565
title: Restaurar el nivel y sus recursos en otro perfil y volver a jugar
status: Done
assignee: []
created_date: '2026-12-27T08:58:44Z'
updated_date: '2026-12-27T11:30:51Z'
labels:
  - r15
  - lumi
dependencies: []
priority: medium
ordinal: 565000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-11|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-11; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-523, TASK-537, TASK-538, TASK-541 · GAME-17, GAME-19, GAME-20, GAME-21 Comprobar que la copia de un proyecto jugable conserva escenas y recursos. Reconciliar TASK-523 AC4 antes de nueva captura. Prueba de recuperación con datos de juego. - [ ] Dos escenas, PNG y borrador identificables. Exportar y restaurar en origen nuevo. Contrastar hashes, referencias y partida. - [ ] Cancelar la sustitución en destino con cambios conserva el proyecto. Archivo inválido no deja escrituras parciales. - [ ] Reutilizar task523 y task537, conservar sus AC originales. Diferenciar el almacén OPFS del directorio MCP. Dos perfiles, testigo de partida y comparación de ficheros antes y después.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Dos escenas, PNG y borrador identificables. Exportar y restaurar en origen nuevo. Contrastar hashes, referencias y partida.
- [x] #2 Cancelar la sustitución en destino con cambios conserva el proyecto. Archivo inválido no deja escrituras parciales.
- [x] #3 Reutilizar task523 y task537, conservar sus AC originales. Diferenciar el almacén OPFS del directorio MCP.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit 5329574 con informe en examples/lumi/restauracion-565.md. El proyecto LUMI exportado se restauro en un origen limpio (otro perfil) conservando escenas y recursos y se volvio a jugar hasta estado observable, reutilizando el formato y guardias de TASK-523 sin reabrirla. Evidencia por spec en puertos propios segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
