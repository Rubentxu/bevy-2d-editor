---
id: TASK-820
title: Studio E2-01 | Pintar y regenerar un sprite en Sprite y Atlas
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:20:02Z'
updated_date: '2027-01-01T05:08:14Z'
labels:
  - studio-nativo
  - studio-e2-01
dependencies:
  - TASK-818
  - TASK-798
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - frontend/src/components/SpriteStudioPanel.tsx
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - docs/studio-consolidacion/prototipos/index.html#arte
  - docs/studio-consolidacion/paridad/E2-01.md
priority: medium
ordinal: 820000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en sprites. Abrir la fuente desde la selección de Escena en E2. Usar sprite.compose_export y mantener las herramientas de atlas en este espacio.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y fuente y comparación de píxeles por cuadro. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En dos cuadros y dos capas, pintar sobre el segundo y alternar visibilidad actualiza vista y PNG compuesto sin descarga manual. El primero sigue igual.
- [ ] #2 Cancelar una pincelada no crea cambios. Confirmarla, deshacer y rehacer conserva capas, transparencia y selección. Reabrir recupera fuente y PNG coherentes.
- [ ] #3 Control negativo. Una fuente rota o no editable señala la ruta y deja el último PNG válido intacto. Un derivado solo no se presenta como fuente multicapa.
- [ ] #4 En la celda 24 pintar un píxel fuera del dibujo. Ocultar el retoque, borrarlo y deshacer devuelve exactamente los píxeles esperados sin alterar la celda 25 ni la fuente original.
- [ ] #5 Verificar en la revisión candidata las filas activas de E2-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar fuente y comparación de píxeles por cuadro y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T05:08:14Z

---

Claim on branch mcode/task-820 (base f07a193=origin/main B01-B05+E1-01) in isolated worktree /var/tmp/mcode-820. Reserve: wasm_sprite_studio/AtlasStudioPanel + SpriteStudioPanel + sprite/atlas domain + sprite_cli/atlas_sprite service (ops 798/799 in main). Blocked lanes untouched: play-window studio.rs/studio_ui.rs (E1-02 mcode-818), loader/game_plan (B04), playtest_app (TASK-816). No push, no close.

---
<!-- COMMENTS:END -->
