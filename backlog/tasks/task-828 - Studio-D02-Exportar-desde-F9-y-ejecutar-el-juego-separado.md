---
id: TASK-828
title: Studio D02 | Exportar desde F9 y ejecutar el juego separado
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:21:56Z'
updated_date: '2027-01-01T09:29:31Z'
labels:
  - studio-nativo
  - studio-d02
dependencies:
  - TASK-814
  - TASK-818
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/export.rs
  - crates/editor-application/src/doctor/game_plan.rs
  - docs/studio-consolidacion/paridad/D02.md
priority: high
ordinal: 828000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en distribución del jugador. Usar la plantilla actual y game_plan. Separar atajos del entorno web y preservar el acceso por menú. No publicar una versión.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y manifiesto y trazas de arranque sin árbol fuente. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 F9 nativo y menú construyen en carpeta nueva. El manifiesto identifica revisión, ejecutable y dependencias de ejecución. No incluye credenciales, herramientas de prueba ni rutas locales absolutas.
- [ ] #2 Desde otra ruta con perfil limpio sin Studio, el jugador reproduce la misma escena, cámara de juego y entradas que F5. Cambiar zoom editorial no altera el juego.
- [ ] #3 Control negativo. Un PNG ausente, clip inválido o instancia incompatible bloquea F9 con enlace al origen sin impedir guardar el borrador. Corromper un recurso invalida la verificación.
- [ ] #4 Verificar desde otra ruta el binario sin Studio ni el árbol fuente. Un clip o material obligatorio sin proyección bloquea la exportación con identidad y motivo, sin bloquear guardar el proyecto.
- [ ] #5 Verificar en la revisión candidata las filas activas de D02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar manifiesto y trazas de arranque sin árbol fuente y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T09:29:31Z

---

Claim mcode-goal: worktree /var/tmp/mcode-828 branch mcode/task-828 from origin/main 0877070. Terrain: doctor::game_build, play-window/export.rs, package/player run. No push/merge/close.

---
<!-- COMMENTS:END -->
