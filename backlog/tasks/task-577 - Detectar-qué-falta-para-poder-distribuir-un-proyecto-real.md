---
id: TASK-577
title: Detectar qué falta para poder distribuir un proyecto real
status: Done
assignee: []
created_date: '2026-12-27T14:54:34Z'
updated_date: '2026-12-27T21:07:33Z'
labels: []
dependencies: []
priority: high
ordinal: 577000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-04 · El usuario debe saber qué se incluye y cómo corregir pérdidas antes de invertir tiempo en construir.
editor-application, modelo y adaptador de lectura. Primer game.plan desde CLI.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-61, TASK-71, TASK-187, TASK-238, TASK-523, TASK-559, TASK-563
Tests de dependencia indirecta, recurso compartido, ruta con espacios y escena inicial inválida. Comparar plan antes y después.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-04), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resolver perfil, inicio, escenas ordenadas, transiciones y dependencias transitivas desde snapshot. Informar ruta de referencia, origen y destino, incluidas variantes y recursos dinámicos declarados.
- [x] #2 Diagnósticos navegables de controlador, gráfica o plugin no soportado, archivo ausente, formato incompatible, ID duplicado, pérdida de semántica y destino sin plantilla. Distinguir error bloqueante de aviso cosmético.
- [x] #3 Ejecutar en seco sin crear salida ni arrancar ventana. Cambiar una dependencia invalida el plan. Cubrir LUMI y otro proyecto sin rutas fijas.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:33Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
editor-game-plan-cli (doctor/game_plan.rs): perfil/inicio/escenas ordenadas/transiciones/cierre transitivo con orígenes y variantes; 8 diagnósticos bloqueantes + semantic_loss/unreachable como aviso, navegables (code/severity/origin_path/origin_ref/hint); fingerprint con inputs por fichero, fingerprint_is_current para invalidación; dry-run puro (list/read/exists). Verificado por supervisor: --test game_plan 13/13. Commit 2758b3e. Plan LUMI real: 8 escenas, lumi.png ausente detectado bloqueante (exit 1).
<!-- SECTION:FINAL_SUMMARY:END -->
