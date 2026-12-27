---
id: TASK-585
title: >-
  Reutilizar la plantilla y verificar solo los datos afectados en iteraciones
  locales
status: To Do
assignee: []
created_date: '2026-12-27T14:55:43Z'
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
