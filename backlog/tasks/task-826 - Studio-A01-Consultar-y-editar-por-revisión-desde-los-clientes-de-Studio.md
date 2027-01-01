---
id: TASK-826
title: Studio A01 | Consultar y editar por revisión desde los clientes de Studio
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-31T17:21:29Z'
updated_date: '2027-01-01T15:24:30Z'
labels:
  - studio-nativo
  - studio-a01
dependencies:
  - TASK-813
  - TASK-815
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
  - docs/studio-consolidacion/paridad/A01.md
priority: medium
ordinal: 826000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en adaptadores Rust. Usar inventario y permisos de los clientes existentes. Sin servidor obligatorio, agente en FixedUpdate ni operación por gesto.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y respuestas y lecturas independientes de los clientes. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Consultar proyecto, selección y destino en SDK, CLI y MCP bajo demanda. Ejecutar el mismo cambio autorizado sobre copias equivalentes. El SDK local funciona sin GUI.
- [ ] #2 Devolver ID, revisión, cambios, dependencias invalidadas y diagnóstico. Una lectura independiente comprueba persistencia y deshacer compartido con Studio. Adjuntar captura o replay por referencia si se midió.
- [ ] #3 Control negativo. Una sesión caducada, permiso ausente o revisión antigua rechaza el cambio sin sobrescribir. Un efecto sin observar queda expresamente sin verificar.
- [ ] #4 Filtrar capacidades por operación, destino, selección y permiso antes de entregar contexto. Devolver revisión, delta, persistencia, cumplimiento geométrico y evidencia por separado. Cargar imágenes o trazas bajo demanda.
- [ ] #5 Verificar en la revisión candidata las filas activas de A01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar respuestas y lecturas independientes de los clientes y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T08:41:01Z

---

Claimed by mcode-goal in worktree /var/tmp/mcode-826 branch mcode/task-826 base origin/main 0877070. Scope: inventory consultation filter (operation/destination/permission, selection resolved first) + discovery service consumption + cross-client revision edit evidence (CLI/SDK/MCP, stale/permission/closed-session negatives). Live Bevy window NOT_RUN declared.

---

created: 2027-01-01T08:58:45Z

---

Evidence (branch mcode/task-826, base origin/main 0877070; commits 955a6f8 claim, b40b99e feat, e5a655c tests, 00c040a parity doc). AC4: consult_capabilities in editor-protocol inventory filters by operation/family, destination surface and granted permission before context; discovery-query consumes it (editor-application discovery.rs), returns document revision, no media payload; stale selection fails typed before consultation. AC1/2/3: a01_revision_clients 4/4 on real binaries — same translation.x -270->42 revision-guarded edit on equivalent CLI/SDK/MCP copies, independent read-back (other client + stored file, y=-116 intact), stale revision_conflict with bytes unchanged on all three, MCP --read-only permission_denied, closed SDK session dispatches nothing; ChangeSet preview delta + shared-history undo/redo persisted and reopened. Counts: protocol 31, application lib 229+1 ignored, discovery int 5, changeset 11, channels793 4, a01 4. NOT_RUN declared (criterion stays open on those surfaces): live Wayland Bevy window, WebMCP browser execution, Code Mode OpenSandbox executor. Revert: git revert 00c040a e5a655c b40b99e (955a6f8 claim only). Tmpdirs: /var/tmp/mcode-826-tmpdir, worktree /var/tmp/mcode-826.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 3cfbdab352c6 tree 9cfd06b900e6; closed via scripts/backlog-close.mjs 2027-01-01. Integrado en origin/main (rebase limpio sobre 07d8f38, sin conflictos ni glue; commits 118da76 c301764 494c416 bc1f3d8 1cb421c + fix clippy propio 3cfbdab). Evidencia reejecutada en arbol unido: a01_revision_clients 4/4 (con binario fresco; el fallo inicial fue binario compartido obsoleto del target, no del codigo), editor-protocol 31 (passport 139), application lib 230+1 ignored, discovery 5, changeset_service 11, changeset_undo_redo 7, capability_channels_793 4, pin editor-scene-cli 86. Gates PipelineK quick+contracts PASS para HEAD 3cfbdab352c64b6c8c5835ee87c270824b7fd09d tree 9cfd06b900e6fd36b3a4375474e9a75c6b23a02f548ecc3259d44e392110c283; lane OpenSandbox REAL 16/16 PASS (0 sandboxes residuales). NOT_RUN declarados, nunca PASS: ventana Bevy Wayland viva, ejecucion WebMCP en navegador, Code Mode OpenSandbox executor por A01 (PARTIAL original respetado).
<!-- SECTION:FINAL_SUMMARY:END -->
