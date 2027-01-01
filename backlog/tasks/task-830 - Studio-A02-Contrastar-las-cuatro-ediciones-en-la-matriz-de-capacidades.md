---
id: TASK-830
title: Studio A02 | Contrastar las cuatro ediciones en la matriz de capacidades
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:22:23Z'
updated_date: '2027-01-01T16:07:03Z'
labels:
  - studio-nativo
  - studio-a02
dependencies:
  - TASK-826
  - TASK-819
  - TASK-823
  - TASK-825
  - TASK-828
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - docs/agentic-parity-matrix.md
  - crates/editor-protocol/src/inventory.rs
  - docs/studio-consolidacion/paridad/A02.md
priority: medium
ordinal: 830000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en pruebas de canales. Separar GUI web de nativa en la matriz existente. Seleccionar una operación significativa por espacio, mantener inventario vigente y evitar inferir paridad del catálogo.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y matriz enlazada con casos y resultados por canal. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Comparar mover entidad, regenerar sprite y atlas, editar marcador y cambiar clave por ID en copias equivalentes. Registrar por canal soporte, permiso, persistencia, primer efecto y exportación.
- [ ] #2 Contrastar GUI nativa, web, Rust, CLI, SDK, MCP, WebMCP y Code Mode según disponibilidad. Referenciar revisión y evidencia reproducible. Medir viajes, tiempo y bytes del lote y pasos equivalentes.
- [ ] #3 Control negativo. Inyectar una operación que persiste sin efecto y otra denegada. La matriz distingue ambos casos y deja como NOT_RUN lo no ejecutado.
- [ ] #4 Para cada operación distinguir disponibilidad declarada, probada, no aplicable y pendiente por canal. Verificar un éxito técnico con objetivo incumplido y un conflicto sin cambios. No atribuir a la GUI nativa una prueba web.
- [ ] #5 Verificar en la revisión candidata las filas activas de A02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar matriz enlazada con casos y resultados por canal y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T16:07:03Z

---

Claimed by mcode-goal in worktree /var/tmp/mcode-830 branch mcode/task-830 base origin/main 39c3107. Scope: contrast the four editions (entity move, sprite+atlas regenerate, marker edit, rig key edit by ID) across declared surfaces (Rust service, CLI, SDK server, MCP, WebMCP catalog, Code Mode allowlist; native/web GUI live execution NOT_RUN declared) on equivalent copies, with persisted-no-effect and denied negative controls, trips/time/bytes measurements, and INT-A02 parity evidence per ID. Consumes E1/E2/E3/E4/A01 as integrated; D02 export leg pending integration in mcode-828 stays NOT_RUN. No production atlas/clips/rig edits, no push, no close.

---
<!-- COMMENTS:END -->
