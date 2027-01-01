---
id: TASK-825
title: Studio E4-02 | Mantener el rig unido al cuerpo del guardián
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:21:14Z'
updated_date: '2027-01-01T08:23:52Z'
labels:
  - studio-nativo
  - studio-e4-02
dependencies:
  - TASK-824
  - TASK-816
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/rig_runtime.rs
  - examples/lumi/animacion-567.md
  - docs/studio-consolidacion/prototipos/index.html#rig
  - docs/studio-consolidacion/paridad/E4-02.md
priority: medium
ordinal: 825000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en ejecución Bevy. Seguir el guardián editado en LUMI con rig_runtime y el cuerpo existente. Evitar otra simulación física y no modificar el control de plataformas.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y trazas de cuerpo y hueso junto a capturas equivalentes. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una clave editada cambia visualmente el miembro esperado en el tick seleccionado. Comparar posición de anclaje y cuerpo al andar, girar y reiniciar en Play y jugador.
- [ ] #2 Alternar dos instancias del rig conserva la pose de la no editada. Volver a Escena mantiene la selección. Deshacer restaura la pose antes y después de recargar.
- [ ] #3 Control negativo. Quitar rig_studio en una copia hace fallar la comparación aunque el cuerpo se desplace. Detectar doble giro o deriva con un anclaje asimétrico.
- [ ] #4 Equipar solo la segunda instancia. Verificar la pieza vinculada y anclaje mundial al cambiar perfil, reiniciar y exportar. Detectar una pieza desalineada aunque la jerarquía y Ready sean correctos.
- [ ] #5 Verificar en la revisión candidata las filas activas de E4-02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar trazas de cuerpo y hueso junto a capturas equivalentes y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T08:23:51Z

---

Claim on branch mcode/task-825 (base ae8a69b=origin/main B01-B06+E1-01+E1-02+E2-01) in isolated worktree /var/tmp/mcode-825. Reserve: rig attach/deform adherence (rig_runtime projection, slots/skinning consumers, guardian LUMI case). Untouched: E4-01 pose/IK in mcode-824 (consume only), play-window studio.rs (E1-03), atlas/clips E2/E3 lanes, other worktrees. No push, no close.

---
<!-- COMMENTS:END -->
