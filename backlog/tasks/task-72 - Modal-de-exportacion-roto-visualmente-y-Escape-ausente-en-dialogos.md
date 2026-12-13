---
id: TASK-72
title: Modal de exportacion roto visualmente y Escape ausente en dialogos
status: In Progress
assignee: []
created_date: '2026-12-13T08:39:58Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 72000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX automatizado 2026-12-13 (/tmp/ux-walkthrough.md, capturas /tmp/ux-shots/): el modal Export Rust se renderiza como bloque blanco al final de pagina, botones pegados, fuente vacia a 1,5 s y sin avisos ni alcance; Escape no cierra ni Export ni ImportDialog. TASK-71 cubre rol/testid/navegacion de avisos; esta tarea cubre el render y el cierre por teclado de ambos dialogos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El modal de exportacion se renderiza como dialogo centrado y usable (codigo legible, botones separados, avisos visibles) a 1280x720 y en ventana estrecha
- [ ] #2 Escape cierra Export e ImportDialog y devuelve el foco al elemento que los abrio
- [ ] #3 Sin seleccion que exportar o con errores, el modal lo dice en texto visible en lugar de quedarse en blanco
<!-- AC:END -->
