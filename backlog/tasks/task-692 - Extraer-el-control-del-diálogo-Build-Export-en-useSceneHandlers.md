---
id: TASK-692
title: Extraer el control del diálogo Build/Export en useSceneHandlers
status: Done
assignee: []
created_date: '2026-12-28T12:43:16Z'
updated_date: '2026-12-28T14:05:02Z'
labels:
  - frontend-build
  - r25
  - r25-22
dependencies: []
priority: medium
ordinal: 692000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-22 · frontend/src/hooks/useSceneHandlers.ts:1085,1672,2500 mezcla guardado, empaquetado y navegación; en :1774 un fallo de Export se anuncia como Build. Extraer primero el control del diálogo con modo Build o Export.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El control del diálogo se extrae con modo Build o Export distinguido y una respuesta tras cancelación no reabre el diálogo.
- [x] #2 Título y recuperación de cada modalidad comprobados (un fallo de Export ya no se anuncia como Build), con guardado y navegación fuera del cambio.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
BuildExportDialogController extraído con modo Build/Export distinguido y token de vuelo (respuesta tardía tras cancelar no reabre ni descarga ni toastea); el toast de fallo usa el título de la modalidad (un fallo de Export ya no se anuncia como Build). Guardado y navegación quedan fuera del cambio. Evidencia: proof focal 40 aserciones + vecino 92 del worker y --profile all exit 0 reverificado por el supervisor (incluye el proof nuevo). NOT_RUN: pin en quick (seguimiento de fijado en la oleada). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
