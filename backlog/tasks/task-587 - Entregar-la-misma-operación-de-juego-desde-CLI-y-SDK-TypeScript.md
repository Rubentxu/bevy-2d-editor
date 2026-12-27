---
id: TASK-587
title: Entregar la misma operación de juego desde CLI y SDK TypeScript
status: Done
assignee: []
created_date: '2026-12-27T14:56:00Z'
updated_date: '2026-12-27T21:07:39Z'
labels: []
dependencies:
  - TASK-582
priority: high
ordinal: 587000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-10 · Un agente puede descubrir, validar, ejecutar y exportar sin interpretar texto humano.
Despacho nativo, SDK y pasaportes, serializar cambios de catálogo.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-172, TASK-174, TASK-194, TASK-200, TASK-527, TASK-528
Contrato diferencial de peticiones y respuestas y un recorrido real con release identificada. Sin prometer igualdad binaria entre targets.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-10), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Exponer plan, play, stop, build, status, cancel, export y verify como operaciones tipadas. Mantener runtime.launch como simulación y play-scene para regresión. Salida JSON estable con error, fase, identidad y siguiente acción.
- [x] #2 CLI y SDK operan sobre proyecto explícito y misma revisión. Probar idempotencia, conflicto, cancelación, progreso y dos proyectos simultáneos. Sin procesos huérfanos.
- [x] #3 Actualizar inventario y SDK empaquetado. Prueba consumidor TS desde tgz y CLI instalados que genera y verifica el mismo contenido.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:39Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Envelope estable {operation,phase,identity,error,next_action,progress} en editor-build-cli (plan/play/stop/build/status/cancel/export/verify) y GameSdk TS (game.ts+transporte Node+errores discriminados); revision=fingerprint game.plan, build_id inmutable. Probado: idempotencia build/play, revision_conflict, lock+robo stale, cancel por operation-id, stop con identidad /proc (pid reutilizado rechazado), dos proyectos simultáneos sin huérfanos. Inventario: 8 entradas editor-build-cli, re-pin 115→123 consciente; rojo vecino scene_cli 77vs76 = binario stale del target compartido (served==contract con binario fresco), sin tocar. Consumidor TS desde tgz+CLI instalados: árboles byte-idénticos y mismo tar_sha256. Verificado supervisor: game_build 18/18. Commit 8b587d2.
<!-- SECTION:FINAL_SUMMARY:END -->
