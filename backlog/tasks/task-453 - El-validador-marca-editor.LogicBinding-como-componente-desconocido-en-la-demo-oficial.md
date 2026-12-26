---
id: TASK-453
title: >-
  El validador marca editor.LogicBinding como componente desconocido en la demo
  oficial
status: Done
assignee: []
created_date: '2026-12-26T00:56:25Z'
updated_date: '2026-12-26T02:44:40Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: high
type: bug
ordinal: 453000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-26): al abrir Demo-Plataformas, la pestana Problems acumula 3 warnings: Skipping unknown component 'editor.LogicBinding' on entity ent_... El ejemplo oficial viaja con LogicBindings que el validador de la misma sesion no reconoce; la primera impresion del validador es negativa para un alumno nuevo. Registrar editor.LogicBinding en el esquema del validador o suprimir el aviso para componentes nativos de logica, y revisar el fixture. Registro E-018.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Abrir la demo deja Problems sin warnings de LogicBinding
- [x] #2 El validador reconoce los componentes nativos de logica en cualquier proyecto
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: test de integracion con la demo real 2 passed sobre 143c29a. El aviso nacia en Rust (map_components): de los 6 builtins, editor.LogicBinding era el unico que caia al brazo unknown; brazo explicito silencioso como los demas editoriales (ejecuta preview, no es desconocido). Problems limpio en la demo por la ruta GUI real segun el worker. Sin cambio de fixture.
<!-- SECTION:FINAL_SUMMARY:END -->
