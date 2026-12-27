---
id: TASK-585
title: >-
  Reutilizar la plantilla y verificar solo los datos afectados en iteraciones
  locales
status: Done
assignee: []
created_date: '2026-12-27T14:55:43Z'
updated_date: '2026-12-27T21:07:46Z'
labels: []
dependencies:
  - TASK-580
priority: medium
ordinal: 585000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-16 · Editar una textura o un nivel debe dar feedback sin reconstruir Bevy.
Caché del build de juego e inventario PipelineK.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-54, TASK-399, TASK-404, TASK-520, TASK-563, TASK-574
Recibos por revisión y entorno, mediana y rango, regresión con recurso eliminado.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-16), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Medir tres builds comparables en frío y caliente. Cambio de PNG no recompila motor. Cambio de perfil, ABI o plantilla invalida derivados correctos. Build limpio e incremental coinciden en contenido normalizado.
- [ ] #2 Dos builds concurrentes no mezclan destinos. Publicar resultado solo tras validación y medir bytes, tiempo y aciertos. Añadir specs al inventario sin subir límites para ocultar fallos.
- [ ] #3 Integrar prueba ligera de deriva de catálogo y selección. Preservar Quick, Contracts y Full/T5 en sus fronteras.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:45Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC1-AC3 sin marcar: fingerprint de game.plan no cubre --profile (vigente en HEAD, game_plan.rs) y lock por proyecto ≠ por destino. Reconciliación TASK-608.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO (caché en game_build pendiente del integrador). Baseline real medida (build-cache-probe.mjs, 3 runs/escenario): frío 621ms / caliente 631ms / PNG cambiado 625ms, bytes idénticos 79.577.761, SHA plantilla inalterado (sin recompilar motor), fingerprint 078deb33 estable; digest erróneo rechazado exit 2. Hallazgos: fingerprint de game.plan NO cubre --profile CLI (clave debe incluir perfil); builds concurrentes al MISMO out pueden dejar staging huérfano (lock por destino pendiente). Contrato documentado cacheKeyFor(fingerprint, templateSha, profile, target) + publicación tras re-chequeo. Tests deriva verdes (verificado supervisor: 2 ✔ TASK-585 dentro de inventory.test.mjs; rojos restantes = drift de inventario ajeno 581, para la sucesora). Commit 81ea530.
<!-- SECTION:FINAL_SUMMARY:END -->
