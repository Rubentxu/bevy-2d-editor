---
id: TASK-500
title: Preparar descubrimiento de Playwright reproducible desde checkout frío
status: Done
assignee: []
created_date: '2026-12-26T14:05:42Z'
updated_date: '2026-12-26T14:17:25Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:testing
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 500000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R11-CI-01: full.pipeline.kts:16–18,108–114 y playwright-discovery.mjs:60–68. Discovery corre antes de instalar frontend y npx puede no usar dependencias lockeadas. Reusar helper existente y binario local sin descarga implícita. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-K y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Checkout frío con dependencias disponibles instala desde lock antes de discovery; caliente no reinstala.
- [x] #2 Binario ausente/fallo al listar produce diagnóstico, nunca adquisición implícita ni falso PASS.
- [x] #3 Quick intacto y Full conserva inventario, auditorías y resto de gates; medir cold/warm por separado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tests TASK-500 en verde y grep del lister sin descarga implicita sobre ec3a932. En frio el stage corria antes de instalar y npx descargaba un Playwright sin lock para fallar ambiguo; ahora Full prepara desde el lock (npm-ci-if-stale) y sin binario local el lister da list-error nombrado, nunca PASS. Frio tras preparar: 59+172 pares PASS en 10,4 s; caliente 4,6 s. Windows .cmd y frio sin red fuera de alcance: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
