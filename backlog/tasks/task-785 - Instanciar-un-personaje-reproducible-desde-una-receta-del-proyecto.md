---
id: TASK-785
title: Instanciar un personaje reproducible desde una receta del proyecto
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:04Z'
updated_date: '2026-12-30T05:52:51Z'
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

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T05:52:51Z

---

Reserved by mcode-goal in worktree /var/tmp/mcode-785 on branch mcode/task-785 (from origin/main 968f989). Implementing AC1-3: Gallery preview+generate from recipe, open in Rigging with origin identity; gallery.describe vs Rust generator parity with kit/version/seed/input/output record and single high-level recipe; kit name-collision isolation and atomicity when optional provider is absent.

---
<!-- COMMENTS:END -->
