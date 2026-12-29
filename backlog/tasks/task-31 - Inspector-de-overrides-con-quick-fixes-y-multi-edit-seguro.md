---
id: TASK-31
title: Inspector de overrides con quick fixes y multi-edit seguro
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
  - docs/roadmaps/v1.0-stabilization.md#B2D-H6.07
type: task
ordinal: 31000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Errores y cambios se resuelven junto al campo sin navegar paneles a ciegas.

## Evidencia real requerida
Playwright 2 entidades Vec2 mixtos, revert override y navegación desde validation.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/components/InspectorPanel.tsx#MultiInspector

Clave de migración: H6.07 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un override conflictivo muestra origen; valor efectivo y Revert con undo. *(Verificado: detalle origen/efectivo/asset junto al campo y en issues; Revert por campo e issue; banner con Undo contra OperationLog verificado en backend (vuelve 1 override). Playwright AC1 verde.)*
- [x] #2 Multi-edit distingue mixed por eje donde un dato compuesto lo permite; commit único y reversible. *(Verificado: mixed por eje solo en translation.x con translation.y igual; exactamente un SetComponentFieldOnMultiple y Undo unico. Fix backend necesario: el inverso del comando descartaba el batch por entidad (Undo no-op); ahora devuelve pre-estados, test 7/7.)*
- [x] #3 El centro de validación navega al campo afectado; sin reconstruir otro inspector. *(Verificado: evento VALIDATION_NAVIGATE_EVENT enfoca el campo en el panel ya montado, mismo nodo DOM; Playwright 3/3.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-31)**: ADAPT en los 3 AC. El Revert por campo existia pero era inalcanzable para overrides anidados (status por ultimo segmento) y sin origen/efectivo/undo visible; el multi-edit Vec2 no distingula por eje y su Undo era no-op por bug del inverso en processor.rs.
- **Evidencia**: spec nuevo task31-inspector-overrides 3/3; inspector-multiselect 7/7; ux F9 1/1; validation-center-inbox 8/8; editor-bevy multi_select_command 7/7; tsc/eslint/prettier verdes. RED preexistente ajeno: inspector-override.spec.ts 6/6 falla en beforeEach sobre base limpia.
- **Residuales**: PlaceInstance no materializa hijos (AC1 evidenciado con doc sembrado via load_scene_json); mixed por eje solo Vec2 (Color residual); issues de resync agregadas sin campo afectado; Undo del banner sin scene.refresh.
- **Merge**: PR #241 squash `55ae01c` en `origin/main`; CI 12/12 pass.
