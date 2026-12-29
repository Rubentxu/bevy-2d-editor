---
id: TASK-32
title: Normalizar tokens semánticos solo en superficies tocadas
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
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H6.08
type: task
ordinal: 32000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Temas oscuro/claro mantienen contraste sin otro CSS global gigante.

## Evidencia real requerida
Capturas reales light/dark + comprobación de contraste y foco en Playwright.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/styles/tokens.css#tokens

Clave de migración: H6.08 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Jerarquía e Inspector dejan de introducir colores hex hardcoded al tocarse. *(Verificado: inventario antes 79 hex + 4 inline en jerarquia/inspector; despues 0 hex y 0 rgba en selectores tocados, guardado por guard estatico del spec. InspectorPanel.tsx tenia 0 hex y 0 diff.)*
- [x] #2 Estados warning/error/focus tienen tokens semánticos verificables en ambos temas. *(Verificado: tokens --color-warning-*/error-*/success-*/focus definidos en :root y [data-theme=light]; sondas computed-style + contraste medido: texto >=4.5 ambos temas (min 4.61 oscuro / 4.84 claro), badges 5.13-9.44, focos >=5.76; capturas dark/light revisadas.)*
- [x] #3 No hay cambio masivo de CSS fuera de los componentes modificados. *(Verificado: diff acotado a tokens.css +56, bloques jerarquia/inspector de styles.css y 5 lineas en HierarchyPanel.tsx; 420 hex residuales fuera de whitelist declarados.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-32)**: tokens semanticos solo en superficies tocadas; bloque claro en tokens.css por whitelist literal (mover a themes.css seria mecanico).
- **Evidencia**: spec task32-semantic-tokens 3/3 (guard + dark + light) con harness de componentes reales sin WASM; vecinos TASK-30 13/13, TASK-29 12/12, TASK-31 3/3; tsc/eslint/prettier verdes. Preexistentes ajenos reproducidos en base limpia: hierarchy-badges 2 + inspector-override 6 (project.json not found).
- **Residuales**: 420 hex/62 rgba fuera de whitelist en styles.css; .override-reverted-banner solo guard estatico; focus-visible de fila jerarquia resuelve a --color-accent preexistente; overrideStatusColor es codigo muerto (hex retirados sin borrar).
- **Merge**: PR #242 squash `50a3410` en `origin/main`; CI 12/12 pass.
