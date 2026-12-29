---
id: TASK-30
title: 'Jerarquía accesible: teclado, árbol semántico y reparent seguro'
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:55Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-6
dependencies:
  - TASK-29
  - TASK-16
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H6.06
type: task
ordinal: 30000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Una persona puede seleccionar/expandir/reordenar sin depender de mouse.

## Evidencia real requerida
axe + Playwright teclado sin ratón, reparent inválido, focus después de delete.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/components/HierarchyPanel.tsx#HierarchyPanel

Clave de migración: H6.06 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 role tree/treeitem; aria-level/selected/expanded se usan con tabIndex gestionado. *(Verificado: patron APG treeview plano — role tree/treeitem, aria-level/selected, expanded solo en padres, setsize/posinset sobre hermanos visibles; axe acotado al panel cero critical/serious (color-contrast deshabilitado: deuda de token de TASK-32). RED previo: role="" esperado "tree".)*
- [x] #2 Flechas; Home/End; F2; Escape y un movimiento equivalente al drag funcionan sin colisiones con inputs. *(Verificado: spec teclado-sin-raton 13 tests — expandir/colapsar ambas direcciones, F2 commit/cancel con retorno de foco, grab/drop Space y Shift+Space a raiz, Escape cancela agarre/limpia busqueda, tecleo en inputs nunca navega; delete aterriza foco en la fila vecina.)*
- [x] #3 Los cambios de estructura y selección producen el mismo comando/undo que drag and drop. *(Verificado: drop por teclado y por drag emiten identica intencion onReparent [entityId,newParent]; ciclo por teclado rechazado WouldCreateCycle con arbol intacto por la misma seam que el toast de TASK-16.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-30)**: treeview APG plano forzado por el windowing de TASK-36 (DOM plano con setsize/posinset correctos sobre filas desmontadas). Roving tabindex intacto; collapsedIds y grabbedId son estado local del panel.
- **Evidencia**: spec nuevo 13 passed (RED primero); regresiones app real 23 passed (TASK-16, entity-drag-drop, TASK-29) + traversa TASK-36; lint/build:check limpios. delete-key.spec 2/3 fallos preexistentes (welcome overlay, verificado identico sobre base via stash).
- **Residuales**: contraste de tokens (#666 .id) es deuda de TASK-32; estado de colapso solo de sesion (no persistido).
- **Cableado CI (supervisor)**: paso dedicado con config propia puerto 5220, patron TASK-36.
- **Merge**: PR #236 squash en `origin/main`; CI 12/12 pass.
