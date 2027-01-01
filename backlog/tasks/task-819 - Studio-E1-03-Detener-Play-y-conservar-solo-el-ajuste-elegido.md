---
id: TASK-819
title: Studio E1-03 | Detener Play y conservar solo el ajuste elegido
status: In Progress
assignee:
  - '@mcode-goal'
created_date: '2026-12-31T17:19:49Z'
updated_date: '2027-01-01T06:03:34Z'
labels:
  - studio-nativo
  - studio-e1-03
dependencies:
  - TASK-818
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-model/src/runtime_delta.rs
  - crates/editor-model/src/schema.rs
  - docs/studio-consolidacion/prototipos/index.html#escena
  - docs/studio-consolidacion/paridad/E1-03.md
priority: high
ordinal: 819000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en simulación. Acotar F5 y Stop al documento activo sin serializar el World. Conservar las restricciones de RuntimeDelta y ApplyBackPolicy. Sin ampliar el depurador.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y registro de ticks y diferencia de autoría antes y después. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 F5 inicia una sola sesión. Al volver a jugar con la misma cinta se reproducen los primeros pasos del jugador.
- [ ] #2 Stop restaura posición, puntos e inventario. Cámara, selección y borrador previos se conservan. Deshacer afecta únicamente a la última operación de autoría.
- [ ] #3 Control negativo. Con un diálogo activo F5 no inicia la partida. Una modificación en ejecución no altera archivos ni historial al detener.
- [ ] #4 Probar F5 con un campo activo y con el lienzo enfocado. Confirmar que no se duplica la entrada y que Stop descarta estado transitorio. Comprobar la acción de pantalla completa tras resolver F9.
- [ ] #5 Verificar en la revisión candidata las filas activas de E1-03 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar registro de ticks y diferencia de autoría antes y después y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T06:03:34Z

---

Claim on branch mcode/task-819 (base 1f55e7e=origin/main B01-B06+E1-01) in isolated worktree /var/tmp/mcode-819. Reserve: crates/editor-bevy/src/bin/play-window/studio.rs + studio_ui.rs (Stop/apply-back surface: F5 single session, Stop restore, chosen RuntimeDelta apply-back under ApplyBackPolicy, undo only authoring). No loader/game_plan (B04), no sprite/atlas (TASK-820), no playtest_app B06 registration, no push, no close. E1-02/TASK-818 integrates in parallel ahead; rebase later unions it.

---
<!-- COMMENTS:END -->
