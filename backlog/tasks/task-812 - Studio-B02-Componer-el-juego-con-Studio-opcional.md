---
id: TASK-812
title: Studio B02 | Componer el juego con Studio opcional
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:18:00Z'
updated_date: '2026-12-31T23:46:50Z'
labels:
  - studio-nativo
  - studio-b02
dependencies:
  - TASK-811
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-bevy/src/bin/play-window/studio_ui.rs
  - docs/studio-consolidacion/paridad/B02.md
priority: high
ordinal: 812000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en Bevy. Separar registro de herramientas y simulación en play-window. Mantener el plugin privado hasta necesitar otro consumidor. Reutilizar Bevy UI y el mismo World de juego. Sin segundo proceso ni nueva API pública estable.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y binario nativo y trazas con y sin plugin. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El mismo juego abre en modo Studio y sin autoría. Al abandonar el espacio se liberan sus controles y suscripciones. Un solo World ejecuta el juego.
- [ ] #2 La compilación sin autoría ejecuta la misma mecánica y el mismo número de pasos. Cámara editorial y controles quedan fuera del juego.
- [ ] #3 Control negativo. Una doble inscripción del sistema altera el contador de pasos y la prueba la detecta. Un control inactivo no recibe teclas.
- [ ] #4 Comprobar que la misma escena arranca sin servidor, navegador ni proceso hijo. Alternar dos veces entre espacios de trabajo y contar una única instancia de los controles y observadores activos.
- [ ] #5 Verificar en la revisión candidata las filas activas de B02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar binario nativo y trazas con y sin plugin y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T23:46:50Z

---

Claim on branch mcode/task-812 (base bb792a3) in isolated worktree /var/tmp/mcode-812. Reserved files: play-window.rs + bin modules except Studio save/history route (B03). No push, no close.

---
<!-- COMMENTS:END -->
