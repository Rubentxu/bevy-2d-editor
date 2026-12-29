---
id: TASK-29
title: Indexar jerarquía y conservar ancestros en búsqueda
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:55Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-6
dependencies: []
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H6.05
type: task
ordinal: 29000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Buscar hijo mantiene contexto y el cálculo de profundidad pasa a lineal.

## Evidencia real requerida
Vitest/React tests para árbol de 10k, Playwright buscar nieto y seleccionar entidad.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/components/HierarchyPanel.tsx#entityDepth

Clave de migración: H6.05 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 entityById/childrenByParent/depthById se derivan una vez por revisión de escena. *(Verificado: helper puro `buildHierarchyIndex` en `frontend/src/components/hierarchy-index.ts`, derivado con useMemo por identidad de scene una vez por revision; cadena 10k profundidades 0..9999 en test Node.)*
- [x] #2 Search muestra ancestros de coincidencias y conserva indentación; orden y selección. *(Verificado: coincidencias + ancestros con profundidad real; spec Playwright — buscar nieto conserva raiz/padre a 8/24/40 px, oculta ramas ajenas, selecciona con clase selected, limpiar restaura.)*
- [x] #3 Árbol con padres cíclicos o inexistentes no cuelga la UI y presenta warning contextual. *(Verificado: corte del borde que cierra el ciclo + semantica legada para huerfanos; banner `hierarchy-tree-warning` bajo el buscador; falsacion: caminata sin guarda supero 1.000.000 pasos en la fixture ciclica.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-29)**: indice puro derivado una vez por revision (useMemo sobre la identidad del objeto scene, que es la clave disponible: useSceneState publica objeto nuevo por refresh). Sin framework de tests nuevo: tests Node via runner Playwright como en TASK-17/18.
- **Evidencia**: Node 10 passed; Playwright busqueda 2 passed; fitness TASK-19 3 passed; build:check PASS; lint/tsc/prettier limpios. Regresion detectada y verificada PREEXISTENTE: `LogicBadge renders L` (fixture LogicBridgeNode vs condicion LogicBinding del panel) — falla igual con el panel de HEAD; residual para el supervisor.
- **Residuales**: en arboles malformados la profundidad de miembros de ciclo difiere de la legada (AC1 solo exige identidad en bien formados); el poll de 500 ms reconstruye el indice cada ciclo (O(n) acotado).
- **Cableado CI (supervisor)**: ambos specs al paso domain.
- **Merge**: PR #225 squash `6d81528` en `origin/main`; CI 12/12 pass.
