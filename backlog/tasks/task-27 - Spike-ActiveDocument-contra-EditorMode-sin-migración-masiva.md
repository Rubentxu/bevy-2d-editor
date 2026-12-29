---
id: TASK-27
title: Spike ActiveDocument contra EditorMode sin migración masiva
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
  - TASK-26
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H6.03
type: task
ordinal: 27000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
La decisión sobre tabs/Workspace parte de navegación real y costes medidos.

## Evidencia real requerida
Playwright navegación scene→logic→asset→scene con cambios sin guardar.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/App.tsx#EditorMode

Clave de migración: H6.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Se comparan modo global y document tabs usando dos assets; scene; logic y play. *(Verificado: recorridos reales pre-prototipo — scene->logic->scene pierde picker local por remount y NO tiene ruta UI de vuelta; asset dirty->abrir B descarta la edicion en silencio (slot backend unico, sin guarda); tabla completa en frontend/tests/task27-active-document-results.md.)*
- [x] #2 Prototipo vertical valida dirty guards; atajos y estado al cambiar de pestaña. *(Verificado: document tabs desde el registro de modos + guarda dirty generalizada (Save/Discard/Cancel) + Ctrl+1..4; spec 7/7 con falsacion de guarda rota; undo sigue a la tab activa.)*
- [x] #3 Decisión ADOPT/ADAPT/KEEP_AS_IS con blast radius y compatibilidad en Backlog. *(Verificado: **ADAPT** — prototipo retenido (+140/-5, 4 ficheros + DocumentTabs, sin Rust). Blast radius de migracion completa: 20 ficheros/120 refs editorMode/64 setEditorMode/4 definiciones de tipo/11 specs, mas slot unico backend. Primer slice: (1) logic keep-alive, (2) guarda dirty de code, (3) unificar tipos, (4) sesiones backend por asset solo si se demanda.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-27): ADAPT**. El prototipo de document tabs queda en el arbol integrado (PR #238); la migracion masiva NO se justifica — la mitad cara es el backend (slot unico asset/logic), no el estado React. Detalle completo en frontend/tests/task27-active-document-results.md.
- **Evidencia**: spec navegacion 7/7 PASS (RED pre-prototipo y falsacion con guarda rota); regresiones mode-context-bar + multi-scene PASS; keyboard-shortcuts 3 fallos preexistentes probados identicos sobre la base. NOT_RUN: suite completa; recorrido dirty de code; persistencia de tabs (solo sesion por diseno).
- **Cableado CI (supervisor)**: paso dedicado con playwright.task27.config.ts en el job playwright-smoke.
- **Merge**: PR #238 squash en `origin/main`; CI 12/12 pass.
