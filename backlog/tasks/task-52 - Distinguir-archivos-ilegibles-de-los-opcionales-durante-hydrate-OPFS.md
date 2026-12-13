---
id: TASK-52
title: Distinguir archivos ilegibles de los opcionales durante hydrate OPFS
status: In Progress
assignee: []
created_date: '2026-12-12T23:24:20Z'
updated_date: '2026-12-13T02:08:08Z'
labels: []
dependencies: []
references:
  - crates/editor-storage-web/src/opfs_core.rs#hydrate
ordinal: 52000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Un proyecto con un fichero esencial ilegible no se presenta como cargado correctamente.

## Evidencia real requerida
Test fault-injection lectura core vs opcional + Playwright reload real; snapshot/dirty/recovery explícitos.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-storage-web/src/opfs_core.rs#hydrate

Clave de migración: A07 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 hydrate devuelve diagnóstico estructurado de paths fallidos y no silencia errores sobre project.json/escenas referenciadas.
- [ ] #2 Recuperación conserva el último estado válido y muestra al usuario un error accionable.
- [ ] #3 Tests nativos del core y navegador con fallo inyectado de read; no perder comportamiento ante assets opcionales ausentes.
<!-- AC:END -->
