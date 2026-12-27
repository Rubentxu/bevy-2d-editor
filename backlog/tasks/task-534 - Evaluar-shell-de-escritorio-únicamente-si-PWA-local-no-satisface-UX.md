---
id: TASK-534
title: Evaluar shell de escritorio únicamente si PWA/local no satisface UX
status: In Progress
assignee: []
created_date: '2026-12-26T20:37:09Z'
updated_date: '2026-12-27T08:24:35Z'
labels:
  - r14
  - distribucion
  - draft
dependencies: []
priority: low
ordinal: 534000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-15] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-15). **Acción:** draft · **Prioridad:** low · **Oleada:** 4 No recrear frontend. Si falta acceso filesystem, asociación de archivos o experiencia multi-ventana demostrable, pequeño spike Tauri/alternativa con la misma GUI y contrato de datos. Se descarta si no mejora recorrido medido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 [ ] Comparar mismo journey apertura/edición/backup/update, coste de seguridad y mantenimiento; decisión ADOPT/DEFER sin introducir dependencia productiva.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Encaje estudiado (supervision): draft no comprometido. No hay demanda acreditada en el repo (sin issues/usuarios de gestores/OCI/escritorio/crates/nightly); se conserva como evaluacion condicionada a demanda real. No ejecutar sin esa demanda.
<!-- SECTION:NOTES:END -->
