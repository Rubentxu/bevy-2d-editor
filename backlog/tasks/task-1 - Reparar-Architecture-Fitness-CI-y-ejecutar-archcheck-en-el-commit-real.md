---
id: TASK-1
title: Reparar Architecture Fitness CI y ejecutar archcheck en el commit real
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:52Z'
labels:
  - area:rust
  - clase:bug
  - oleada:roadmap-v1
milestone: m-0
dependencies: []
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H0.01
type: bug
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
El job de fitness llega al verificador y no queda rojo por setup-node.

## Evidencia real requerida
Inspeccionar workflow run y logs de GitHub, además de ejecutar npm ci && npm run check en tools/archcheck.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- .github/workflows/archcheck.yml#archcheck

Clave de migración: H0.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El workflow usa cache: npm con cache-dependency-path válido (o elimina caché) y Node soportado. *(Verificado: ci.yml node-version 22 + cache-dependency-path frontend/package-lock.json en todos los jobs; runs green en main desde 8-sep. Casilla marcada en auditoria final 2026-12-12.)*
- [x] #2 En un push/PR del mismo commit se observa el paso archcheck ejecutado y su resultado; no skip.
- [x] #3 Un cambio intencionado que viola una regla existente hace fallar el checker en una prueba aislada. *(Verificado: npm test de tools/archcheck con fixtures de violacion B9 y --list exit 1, en local y en el job archcheck de CI. Casilla marcada en auditoria final 2026-12-12.)*
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Caracterización: los fallos rojos por setup-node (8-sep 10:xx, runs 34214722114/34216843023) ya quedaron resueltos en el trabajo de ese día; runs green en main desde 22:17 8-sep (34285151827→34285949052) y en PRs dependabot (16-sep). Workflow actual ya cumple AC#1: node 22 + cache npm con cache-dependency-path tools/archcheck/package-lock.json existente. Evidencia local AC#3: npm ci && npm run check (all assertions pass) && npm test (fixtures de violación B9 + --list exit 1). AC#2 se verificará con el run archcheck de este PR.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
H0.01 cerrado con evidencia real. El problema original (rojo por setup-node) ya había sido resuelto el 8-sep; esta tarea verificó el contrato completo: AC1 workflow (node 22 + cache npm con cache-dependency-path válido) por inspección y runs green; AC2 run 43100038561 del PR #199 sobre su propio commit — job 'archcheck assertions' SUCCESS con TODOS los pasos ejecutados (Setup Node, Install deps, Run archcheck, fixture tests) sin skips; AC3 fixtures de violación intencionada (B9 + --list exit 1) en npm test local. Evidencia adicional: run 43099097132 (PR #200) confirma los mismos pasos ejecutados en otro commit. Workflows archcheck.yml y archcheck-frontend verificados por CI en cada PR del ciclo.
<!-- SECTION:FINAL_SUMMARY:END -->
