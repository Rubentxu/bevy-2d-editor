---
id: TASK-446
title: Catálogo único de acciones y etiquetas honestas
status: Done
assignee: []
created_date: '2026-12-25T22:02:53Z'
updated_date: '2026-12-25T23:16:55Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:action-catalog
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 446000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
E-003/E-012: reconciliar atajos anunciados y etiquetas de creación; E-004 versión About oportunista si comparte ámbito.
Reserva: action-catalog
Referencias: useKeyboardShortcuts.ts, AppShell.tsx, catálogo de acciones, Code Editor
Antecedentes: TASK-45, TASK-89, TASK-91
Origen: feedback del curso (R7 ampliado, evidencia E-*/L9 del paquete); sin milestone nuevo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ctrl+N/Ctrl+E solo anunciados si operativos; menú, chuleta y teclado usan catálogo existente.
- [x] #2 Misma acción de crear fichero mantiene terminología coherente; About muestra versión real si se modifica su componente.
- [x] #3 Pruebas Node de catálogo y foco/atajos; conservar accesibilidad y traducciones existentes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre c0505cd (worker: spec nuevo 6 passed, regresiones de superficies 68+16+1 passed). Hallazgo: el menu anunciaba Ctrl+N/O/E y Ctrl+Shift+A sin ningun handler; decision implementar (handlers reales existian) migrando las cinco acciones al catalogo TASK-45 como fuente unica para menu/paleta/teclado, con terminologia unificada (Add Entity, AI Assistant, New File). Condicionada solo en E-004: About hardcodea v0.80.0 frente a version real 0.110.13 -> sucesora TASK-448. Ctrl+O sin asercion GUI de efecto y fallo task97 preexistente ajeno: declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
