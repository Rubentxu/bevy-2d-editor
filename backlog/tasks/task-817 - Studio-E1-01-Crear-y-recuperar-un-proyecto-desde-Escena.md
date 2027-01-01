---
id: TASK-817
title: Studio E1-01 | Crear y recuperar un proyecto desde Escena
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:19:17Z'
updated_date: '2027-01-01T02:12:48Z'
labels:
  - studio-nativo
  - studio-e1-01
dependencies:
  - TASK-812
  - TASK-813
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio_ui.rs
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - docs/studio-consolidacion/prototipos/index.html#escena
  - docs/studio-consolidacion/paridad/E1-01.md
priority: high
ordinal: 817000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en interfaz Bevy. Implementar el inicio nativo, recientes, copia de ejemplo y recuperación de borradores. No ejecutar código del proyecto al abrirlo.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y grabación de primera apertura y prueba de recuperación. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sin terminal, crear una sala vacía en una ruta nueva, guardarla, cerrar y abrir desde recientes. Clonar un ejemplo conserva el original intacto.
- [ ] #2 Con cambios pendientes, cambiar de proyecto permite guardar, descartar o cancelar. Tras interrupción se puede comparar y recuperar el borrador sin sustituir el último guardado.
- [ ] #3 Control negativo. Una ruta reciente inexistente o un project.json inválido ofrece localizar o volver. Cancelar no pierde el documento activo ni cambia su revisión.
- [ ] #4 Abrir la misma sala por dos rutas de usuario, incluida una con caracteres acentuados. Cancelar salida con trabajo pendiente, comprobar el borrador y restaurar el foco de edición.
- [ ] #5 Verificar en la revisión candidata las filas activas de E1-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar grabación de primera apertura y prueba de recuperación y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T02:12:48Z

---

Claim on branch mcode/task-817 (base 34ef0c9=origin/main B01+B02+B03) in isolated worktree /var/tmp/mcode-817. Reserve: crates/editor-bevy/src/bin/play-window/studio.rs + studio_ui.rs (Studio project/scene session: create/clone/recents/draft recovery/pending switch). No loader/game_plan (B04 reserve), no push, no close.

---
<!-- COMMENTS:END -->
