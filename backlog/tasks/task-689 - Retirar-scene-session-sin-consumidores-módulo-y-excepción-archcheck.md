---
id: TASK-689
title: Retirar scene-session sin consumidores (módulo y excepción archcheck)
status: Done
assignee: []
created_date: '2026-12-28T12:42:46Z'
updated_date: '2026-12-28T13:39:02Z'
labels:
  - frontend
  - r25
  - r25-19
dependencies: []
priority: low
ordinal: 689000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-19 · frontend/src/scene-session/index.ts:39-150 mantiene otro estado; sin importación directa encontrada en src/tests; excepción en tools/archcheck/check.ts:457. Verificar exports, entrada de paquete, imports dinámicos y bundle.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Verificados exports, entrada de paquete, imports dinámicos y bundle: sin consumidores, se retiran el módulo y su excepción en archcheck juntos.
- [x] #2 Probar abrir, editar, deshacer y cambiar de escena tras la retirada.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Verificada la ausencia de consumidores (grep en src/tests/configs/bundle, exports dinámicos y símbolos exportados sin llamantes; package.json sin exports) y retirados el módulo y la excepción B9 juntos. Evidencia: tsc --noEmit, archcheck 23/23, --profile quick exit 0 reverificado por el supervisor, y Playwright focales del worker (undo tras editar; cambio A→B→A) verdes. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
