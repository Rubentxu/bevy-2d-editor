---
id: TASK-45
title: Unificar catálogo semántico de comandos para menú, paleta y shortcuts
status: Done
assignee: []
created_date: '2026-11-11T20:13:00Z'
updated_date: '2026-12-25T09:18:57Z'
labels:
  - area:rust
  - clase:enhancement
  - oleada:roadmap-v1
milestone: m-6
dependencies:
  - TASK-26
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H6.09
type: enhancement
ordinal: 45000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Una acción se define una vez y se muestra coherentemente en todas las superficies.

## Evidencia real requerida
Prueba UI de misma acción desde menú, paleta y keyboard; igualdad resultado y undo.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/hooks/useAppCommandPalette.ts#useAppCommandPalette

Clave de migración: H6.09 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una acción Scene real declara id; disponibilidad; etiqueta y atajo en un único descriptor. *(Verificado: edit.delete/edit.undo/edit.redo declarados una vez en frontend/src/commands/editorCommands.ts con id, label, group, shortcut, alternateShortcuts, isAvailable y run tipado.)*
- [x] #2 Menu; palette; shortcut y contexto invocan el mismo caso de uso tipado. *(Verificado: menu, paleta, atajos, cheat sheet y menu contextual de jerarquia proyectan el descriptor; Playwright 5/5 — Delete por las 4 superficies y Ctrl+Z restaura igual.)*
- [x] #3 No introducir un motor de comandos genérico ni duplicar políticas de negocio. *(Verificado: lista cerrada tipada sin registro ni despacho por string; el matching literal sigue en el router existente; ningun comando del catalogo cambia de modo ni usa setters crudos.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-45)**: catalogo semantico minimo con 3 acciones migradas (delete/undo/redo); resto conserva cableado actual hasta migrarlas una a una. Divergencias unificadas de paso: menu deshabilita Undo/Redo sin historial como el teclado; Delete por menu/paleta borra el lote multi-seleccion como el teclado.
- **Evidencia**: spec task45-command-catalog 5/5; menu-controls 3/3; search-command-v2 14/14; ux-* @full 64 verdes; tsc/eslint/prettier verdes. Fallos ajenos reproducidos en base limpia: keyboard-shortcuts 2, delete-key 2, menu-visibility 1.
- **Residuales**: resto de acciones sin migrar; matching literal en router existente; indicadores Undo/Redo de ModeContextBar y botones heredados de toolbar intactos.
- **Merge**: PR #245 squash `88de441` en `origin/main`; CI 12/12 pass.
