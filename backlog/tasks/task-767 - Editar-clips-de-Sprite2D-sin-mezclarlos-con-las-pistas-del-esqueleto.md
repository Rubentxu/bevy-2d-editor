---
id: TASK-767
title: Editar clips de Sprite2D sin mezclarlos con las pistas del esqueleto
status: To Do
assignee: []
created_date: '2026-12-29T10:45:58Z'
labels:
  - estudios-2d
  - animación
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/Inspector/AnimationClipSection.tsx
  - frontend/src/components/InspectorPanel.tsx
priority: high
ordinal: 767000
workflow_history:
  - at: '2026-12-29T10:45:58Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los clips regulares del inspector tienen asignaciones y marcadores diferentes a las claves de hueso.

Reutilizar TASK-59, TASK-60, TASK-66, TASK-120, TASK-169. Punto de entrada en frontend/src/components/Inspector/AnimationClipSection.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir el clip desde una entidad Sprite2D con atlas regular. Mostrar fotogramas y marcas, asignar, renombrar y volver con la selección intacta.
- [ ] #2 Comparar anim.clip_upsert, anim.assign, anim.marker_add y anim.clip_rename con la edición visual usando dos entidades. Las referencias sobreviven al guardado.
- [ ] #3 Una marca por cruce y actor. Al detener se ve un fotograma, no la hoja entera. Un rango inválido no corrompe el clip.
<!-- AC:END -->
