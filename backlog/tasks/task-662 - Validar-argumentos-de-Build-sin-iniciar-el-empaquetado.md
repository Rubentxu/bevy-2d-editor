---
id: TASK-662
title: Validar argumentos de Build sin iniciar el empaquetado
status: Done
assignee: []
created_date: '2026-12-28T09:38:00Z'
updated_date: '2026-12-28T11:12:11Z'
labels:
  - adaptadores
  - r24
  - r24-09d
dependencies: []
priority: medium
ordinal: 662000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-09d · execute_build combina lectura de flags, validación y ejecución.
Extraer una petición de construcción tipada a partir de argv y conservar la traducción de errores de la CLI.
Antecedentes TASK-602
Base 1245cc5 · crates/editor-application/src/doctor/game_build_cli.rs:313
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El mismo proyecto con y sin --run genera las opciones anteriores en un test sin procesos.
- [x] #2 La ausencia de un valor o un flag desconocido devuelve el diagnóstico de uso anterior sin abrir plantilla ni destino.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
BuildCliRequest + parse_build_request puros extraídos en game_build_cli.rs; execute_build solo ejecuta la petición; mismos diagnósticos de uso (exit 2) sin abrir plantilla ni destino. Evidencia: cargo test -p editor-application game_build -> 40 passed total (supervisor reverificado). Commit 541a473.
<!-- SECTION:FINAL_SUMMARY:END -->
