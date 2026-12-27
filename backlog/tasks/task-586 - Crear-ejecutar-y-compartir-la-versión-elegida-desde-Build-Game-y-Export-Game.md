---
id: TASK-586
title: Crear, ejecutar y compartir la versión elegida desde Build Game y Export Game
status: To Do
assignee: []
created_date: '2026-12-27T14:55:52Z'
labels: []
dependencies:
  - TASK-582
  - TASK-581
priority: high
ordinal: 586000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-09 · Completar el recorrido gráfico sobre las mismas operaciones nativas.
Comandos de GUI, menús, accesibilidad, progreso y resultado.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-71, TASK-72, TASK-76, TASK-90, TASK-136, TASK-526, TASK-553
Grabación breve opcional y prueba Playwright con postcondición del artefacto real y su ejecución.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-09), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Selector de destino y perfil con escena inicial, lista ordenada, icono, nombre, versión y estimación. Acción primaria Build & Run. Errores enlazan al objeto o recurso. Preservar Ctrl+E para Rust.
- [ ] #2 Progreso por fase, cancelar, reintentar, abrir carpeta y exportar el build identificado. Avisar si el proyecto cambió. Ninguna acción disponible sin capacidad real o explicación.
- [ ] #3 Recorrido completo solo con teclado y a 1280 px. Probar foco al cerrar, texto accesible, destino existente, espacio insuficiente y versión nueva durante el build.
<!-- AC:END -->
