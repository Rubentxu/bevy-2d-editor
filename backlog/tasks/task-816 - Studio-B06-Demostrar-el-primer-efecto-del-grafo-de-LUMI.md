---
id: TASK-816
title: Studio B06 | Demostrar el primer efecto del grafo de LUMI
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:18:59Z'
updated_date: '2027-01-01T02:55:58Z'
labels:
  - studio-nativo
  - studio-b06
dependencies:
  - TASK-814
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/examples-bevy-harness/src/loader.rs
  - examples/lumi/comparativa-807.md
  - docs/studio-consolidacion/paridad/B06.md
priority: high
ordinal: 816000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en replay. Usar el caso de TASK-807 sobre una copia de proyecto completa. Registrar los grafos existentes en la carga compartida. Sin implementar un editor de lógica ni modificar el historial de TASK-807.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y cinta reproducible y trazas antes y después por destino. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Conservar procedencia de escena, regla y guardián. Ejecutar misma cinta y paso fijo con y sin la regla editada. Identificar el primer tick y valor que difieren.
- [ ] #2 Play, prueba sin ventana y jugador reproducen el efecto esperado y el reposo sin entrada. Un lector independiente comprueba la velocidad o posición real del actor.
- [ ] #3 Control negativo. Desregistrar el grafo reproduce la falta de divergencia y hace fallar el ensayo aunque disco y evaluador aislado coincidan.
- [ ] #4 Registrar el primer tick en que se diferencia la conducta del guardián al desactivar la regla. Un cambio en JSON sin diferencia de comportamiento no supera el ensayo.
- [ ] #5 Verificar en la revisión candidata las filas activas de B06 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar cinta reproducible y trazas antes y después por destino y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T02:43:35Z

---

Claimed by mcode-goal in worktree /var/tmp/mcode-816 branch mcode/task-816 base origin/main 34ef0c9. B04 (TASK-814) integrating in parallel in /var/tmp/mcode-814 (not touched): implementing B06 against current main, union left ready for rebase when B04 lands. Scope: shared-load registration of existing user graphs + first-effect tape with negative control; no logic editor, no TASK-807 history change.

---

created: 2027-01-01T02:55:58Z

---

Candidate mcode/task-816 @ ae4cf4d (+ evidence docs next). Shared-load registration (register_project_logic_graphs recursive + build_document_app_with_project_graphs in playtest_app.rs) and B06 tape test: first divergence tick=2 (first held ArrowRight), velocity_x=220, rest identical pre-input and 0 after release; negative control unregistered == baseline X over 10 ticks while isolated evaluator decides 220. PASS headless/evaluator; NOT_RUN live Wayland window keyboard and HeadlessRunner/player executor (no logic executor in headless bundle; play-window binary flat reader also misses nested canonical layout) — AC2/AC5 stay open for independent verification. Regressions: task816 2, task612 3, task579 3, play_window_headless 3, replay_preview_differential 4, adapter_contract 17, lib logic-filtered 147 passed. No B04 files touched; union = rebase + rerun test.

---
<!-- COMMENTS:END -->
