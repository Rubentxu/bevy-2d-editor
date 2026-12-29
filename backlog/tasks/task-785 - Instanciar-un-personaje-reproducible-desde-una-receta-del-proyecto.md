---
id: TASK-785
title: Instanciar un personaje reproducible desde una receta del proyecto
status: To Do
assignee: []
created_date: '2026-12-29T10:46:04Z'
labels:
  - estudios-2d
  - procedural
  - agent-first
dependencies:
  - TASK-758
  - TASK-782
references:
  - frontend/src/components/GalleryPanel.tsx
  - crates/editor-application/src/extension/generator/character_blueprint.rs
priority: medium
ordinal: 785000
workflow_history:
  - at: '2026-12-29T10:46:04Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La creación procedural necesita distinguir kit instalado, receta, blueprint y la instancia editable resultante.

Reutilizar TASK-215, TASK-216, TASK-219, TASK-228, TASK-597. Punto de entrada en frontend/src/components/GalleryPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde Galería previsualizar y generar un personaje con plantilla y parámetros. Abrir la instancia en Rigging con identidad de origen visible.
- [ ] #2 Comparar gallery.describe y la instanciación aplicable con el generador Rust. Registrar kit, versión, semilla, entradas y salida verificable. Usar una receta de alto nivel en vez de una llamada por hueso.
- [ ] #3 Dos kits con nombres coincidentes no intercambian definiciones. Un proveedor opcional ausente no deja entidades parciales.
<!-- AC:END -->
