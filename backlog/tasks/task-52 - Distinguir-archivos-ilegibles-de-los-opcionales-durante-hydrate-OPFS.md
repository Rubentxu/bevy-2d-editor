---
id: TASK-52
title: Distinguir archivos ilegibles de los opcionales durante hydrate OPFS
status: Done
assignee: []
created_date: '2026-12-12T23:24:20Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - crates/editor-storage-web/src/opfs_core.rs#hydrate
type: task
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
- [x] #1 hydrate devuelve diagnóstico estructurado de paths fallidos y no silencia errores sobre project.json/escenas referenciadas. *(Verificado: HydrateReport/HydrateError con paths esenciales (project.json + escenas del manifiesto, fail-closed si ilegible); esenciales abortan, opcionales solo se registran. 11 tests nuevos del core.)*
- [x] #2 Recuperación conserva el último estado válido y muestra al usuario un error accionable. *(Verificado: apply_hydrate_reads nunca desaloja el mirror; el error viaja por la cadena existente (initEngine -> toast/engine-init-error/Reintentar) nombrando cada path esencial; OPFS durable intacto y recarga limpia recupera.)*
- [x] #3 Tests nativos del core y navegador con fallo inyectado de read; no perder comportamiento ante assets opcionales ausentes. *(Verificado: editor-storage-web 48 passed (TASK-38 sin regresion); hydrate-read-failure 2 passed via gancho DEV simulate-hydrate-read-failure; crash-recovery e engine-init-recovery verdes; tsc limpio.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-52)**: clasificacion esencial/opcional fundada en la estructura real (manifiesto project.json: en que se apoya load_project aguas abajo).
- **Evidencia**: 11 tests core nuevos; spec Playwright con fallo inyectado y recarga real (patron TASK-38); wasm-pack build verde. Residual declarado: project.json legible pero corrupto sigue fallando aguas abajo en parseo (fuera del alcance de ilegible); check wasm32 aislado del crate falla por feature uuid preexistente (build real via wasm-pack compila).
- **Merge**: PR #253 squash `b58c764` en `origin/main`; CI 13/13 pass.
