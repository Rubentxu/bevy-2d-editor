---
id: TASK-823
title: Studio E3-02 | Vincular el clip de Stanley al atlas
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:20:43Z'
updated_date: '2027-01-01T07:40:31Z'
labels:
  - studio-nativo
  - studio-e3-02
dependencies:
  - TASK-822
  - TASK-821
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/native_sprite_projection.rs
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - docs/studio-consolidacion/prototipos/index.html#animacion
  - docs/studio-consolidacion/paridad/E3-02.md
priority: medium
ordinal: 823000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en integración de animación. Trabajar sobre una copia de Islas. Conectar el estado de carrera existente. Sin ampliar las acciones de juego.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y capturas sincronizadas, posiciones e eventos. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Detectar las cuatro referencias a stanley.png sin clip en el ejemplo de partida. Enlazar el clip de carrera y verificar su reproducción en las salas que lo usan tras reabrir.
- [ ] #2 Comprobar el píxel y pivote de E2 en E3 y Escena. Añadir un marcador al segundo cuadro y modificar la duración. Comparar la secuencia completa en Play y jugador. Deshacer y verificar la secuencia anterior.
- [ ] #3 Control negativo. Desconectar el clip señala actor y campo. Una pieza irregular incompatible bloquea la exportación afectada sin perder la fuente.
- [ ] #4 En Correr original contrastar índices 0, 1, 11 y 0 a ticks 0, 3, 35 y 36. La marca situada en cero se emite una vez al cruzar el bucle, nunca al cargar ni al buscar.
- [ ] #5 Verificar en la revisión candidata las filas activas de E3-02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar capturas sincronizadas, posiciones e eventos y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T07:40:31Z

---

Claim: implementando E3-02 en rama mcode/task-823 (worktree /var/tmp/mcode-823) sobre origin/main dc238f9. Reserva: vinculo clip-atlas de Stanley en native_sprite_projection.rs (dominio puro + proyeccion); sin tocar studio.rs de play-window (E1-03/task-819), nucleo de clips E3-01 (task-822, solo consumo) ni atlas_repack E2-02 (solo consumo). Base main: frame_duration_ms comun; ticks a 60/s (3 ticks/frame = 50 ms), compatibles con E3-01 al integrar.

---
<!-- COMMENTS:END -->
