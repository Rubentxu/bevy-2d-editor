---
id: TASK-55
title: >-
  Investigar límites de identidad de extensiones y proxy local sin sobrediseñar
  IAM
status: In Progress
assignee: []
created_date: '2026-12-12T23:24:29Z'
updated_date: '2026-12-12T23:33:14Z'
labels: []
dependencies: []
references:
  - crates/editor-wasm/src/lib.rs#submit_pending_change_set
ordinal: 55000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Las capabilities de un tercero no se basan exclusivamente en strings origin/actor cuando el caller no es confiable.

## Evidencia real requerida
Pruebas adversariales aisladas de principal spoofing, solicitudes no autorizadas al proxy y abuso de coste; no conectar APIs externas reales.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-wasm/src/lib.rs#submit_pending_change_set

Clave de migración: A08 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Documentar actor y límites de confianza efectivos (page/extension/local-proxy) mediante amenazas concretas sin inventar exposición remota.
- [ ] #2 Probar suplantación de un origin Human frente a plugin de terceros; definir si se requiere capability token emitido por el host o aislamiento.
- [ ] #3 Comprobar proxy 127.0.0.1: auth de llamadas locales; origin/content type; cuota y tamaño de request; ADOPT/ADAPT/KEEP_AS_IS según evidencia.
<!-- AC:END -->
