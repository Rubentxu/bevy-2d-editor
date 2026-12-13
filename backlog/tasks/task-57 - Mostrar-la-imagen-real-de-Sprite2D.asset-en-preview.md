---
id: TASK-57
title: Mostrar la imagen real de Sprite2D.asset en preview
status: In Progress
assignee: []
created_date: '2026-12-12T23:25:53Z'
updated_date: '2026-12-13T02:08:08Z'
labels: []
dependencies:
  - TASK-56
ordinal: 57000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: un Sprite2D asignado a un recurso importado muestra su PNG real en edicion y en Play, tanto en entidades directas como instanciadas. Hoy las proyecciones construyen sprites de color sin resolver Sprite2D.asset (preview_runtime.rs spawn_entity/spawn_preview_entity); esta tarea conecta la referencia editorial con el Image de Bevy reutilizando el almacen existente, sin otro catalogo ni otra infraestructura de importacion. El ID de archivo sigue equivaliendo a su path. Depende de B20-01. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-02.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un PNG no cuadrado con transparencia asignado a Sprite2D.asset se ve en edicion y en Play, en entidad directa e instanciada, compartiendo la misma regla de resolucion.
- [ ] #2 La resolucion reutiliza el almacen de recursos existente (AssetReference/bytes); la referencia editorial de la escena no cambia.
- [ ] #3 Un asset ausente produce diagnostico visible o fallback declarado, nunca un crash ni un sprite de color silencioso como si fuera la imagen.
- [ ] #4 Guardar y recargar conserva la referencia y la imagen mostrada.
<!-- AC:END -->
