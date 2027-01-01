---
id: TASK-818
title: Studio E1-02 | Colocar y ajustar una entidad desde escena, árbol e inspector
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:19:35Z'
updated_date: '2027-01-01T04:45:51Z'
labels:
  - studio-nativo
  - studio-e1-02
dependencies:
  - TASK-817
  - TASK-815
  - TASK-814
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio_ui.rs
  - crates/editor-bevy/src/bin/play-window/room_camera.rs
  - docs/studio-consolidacion/prototipos/index.html#escena
  - docs/studio-consolidacion/paridad/E1-02.md
priority: high
ordinal: 818000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en interacción 2D. Resolver el recorrido E1 con Bevy UI y evaluar Feathers solo en transformación y color según DECISION.md. Usar colisión básica existente. Sin abrir otra herramienta de física.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y capturas E1, valores reabiertos y comparación del inspector. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Soltar un PNG, añadir colisión básica y seleccionar desde árbol o lienzo muestra el mismo ID y valores. Arrastrar y editar X por teclado son reversibles. Guardar y reabrir conserva la entidad.
- [ ] #2 En el muelle con seis entidades, mover player de (−270, −116) a (−254, −116). Verificar ambas coordenadas al deshacer, rehacer y reabrir.
- [ ] #3 El orden visual es independiente de la jerarquía. Volver de otro documento restaura selección, zoom, foco y borrador. Comparar controles en dos temas, escala normal y 200 %, teclado y lector real.
- [ ] #4 Control negativo. Un clic en un panel no mueve la escena. Escribir o abrir un diálogo bloquea atajos del lienzo. Reordenar el árbol del Vivero no oculta al jugador.
- [ ] #5 Comparar inspector y selección a 1280 × 800 y 1440 × 900. Cambiar X de −270 a −254 y cancelar otro arrastre. Mantener foco y una sola transacción confirmada sin reconstruir el árbol en cada tick.
- [ ] #6 Verificar en la revisión candidata las filas activas de E1-02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar capturas E1, valores reabiertos y comparación del inspector y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T04:45:51Z

---

Claim on branch mcode/task-818 (base f07a193=origin/main B01-B05+E1-01) in isolated worktree /var/tmp/mcode-818. Reserve: crates/editor-bevy/src/bin/play-window/studio.rs + studio_ui.rs (+ room_camera.rs view state per E1-02 ficha ambito) for place/adjust entity from scene/tree/inspector. No loader/game_plan (B04), no plugin registration (B02) beyond consumption, no playtest_app (TASK-816). CARGO_TARGET_DIR=/var/tmp/mcode-818/target TMPDIR=/var/tmp/mcode-818-tmpdir, builds via bld. No push, no close.

---
<!-- COMMENTS:END -->
