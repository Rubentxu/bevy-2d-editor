---
id: TASK-580
title: Generar una carpeta Linux jugable reutilizando un Player precompilado
status: To Do
assignee: []
created_date: '2026-12-27T14:55:00Z'
labels: []
dependencies:
  - TASK-575
  - TASK-577
priority: high
ordinal: 580000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-06 · Quien crea un juego con componentes admitidos debe poder construirlo sin instalar Rust.
Build Game nativo, plantilla Linux, launcher bevy2d y receta just de desarrollo.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-520, TASK-521, TASK-522, TASK-526, TASK-531
Construir dos proyectos con la misma plantilla y comprobar arranque offline sin checkout, editor, Rust, Node ni scripts auxiliares.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-06), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Seleccionar plantilla compatible por destino, perfil, capacidades y digest. Ensamblar staging con ejecutable renombrado, datos versionados, imágenes, fuentes, licencias y requisitos de sistema. Resolver datos relativos al ejecutable.
- [ ] #2 bevy2d build y build --run prueban juego desde directorio ajeno al repositorio, sin compilar la plantilla por proyecto. Ejecutar requiere permiso separado. Incluir just para desarrolladores y diagnóstico de plantilla ausente.
- [ ] #3 Fallo, cancelación o revisión caducada preservan build anterior. Registrar identidad y tamaños de salida. Rechazar colisiones de ruta y no incluir progreso, fuente ni credenciales.
<!-- AC:END -->
