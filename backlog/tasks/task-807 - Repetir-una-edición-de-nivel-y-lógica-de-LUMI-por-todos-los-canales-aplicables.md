---
id: TASK-807
title: Repetir una edición de nivel y lógica de LUMI por todos los canales aplicables
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:09Z'
updated_date: '2026-12-31T11:30:23Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies:
  - TASK-768
  - TASK-780
  - TASK-796
  - TASK-797
references:
  - scripts/task619-agent-loop.mjs
  - frontend/tests/task619-ux-loop.spec.ts
  - crates/editor-bevy/tests/runtime_sidecar628.rs
priority: high
ordinal: 807000
workflow_history:
  - at: '2026-12-29T10:46:09Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Aprovechar los recorridos existentes para detectar si el salto a estudios modifica efectos o multiplica el coste de crear el mismo cambio.

Reutilizar TASK-560, TASK-619, TASK-628, TASK-673, TASK-754. Punto de entrada en scripts/task619-agent-loop.mjs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sobre copias de un nivel de LUMI autorizado elegir una celda y una regla vinculada al actor. Ejecutar por GUI y por servicio Rust, CLI, servidor SDK, MCP, WebMCP y Code Mode. Revelar el objeto modificado al volver.
- [ ] #2 Comparar celda, grafo, identidad, revisión y primer efecto en replay con lectura independiente. Registrar operaciones semánticas, viajes por transporte, bytes y tiempo por canal en frío y caliente. Comparar lote y paso a paso.
- [ ] #3 Una sesión caducada y la cancelación de un lote conservan el estado acordado. Ninguna ejecución de agente entra en FixedUpdate. Sin host o sandbox registrar NOT_RUN y mantener el hueco visible.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T12:14:50Z

---

Reserved by mcode-goal child agent (worktree /var/tmp/mcode-807, branch mcode/task-807). Implementing cross-channel repeat-edit comparison per AC 1-3.

---

created: 2026-12-30T12:47:12Z

---

Implementation on branch mcode/task-807 (claim ded146d, probes 9a441b4, harness+evidence 83c9442; base origin/main 52c3b25). compare-807.mjs: same edit (paint cell (2,0) + sensor/actuator rule bound to guardian) executed cold+hot via Rust service (in-process, 0 trips), CLI (11 spawns), SDK (11 req), MCP (11 tools/call), Code Mode --plan (11 bridge calls); independent disk read byte-identical across the 5 native lanes; evaluator probe velocity_x=220 held / 0 idle on all copies; headless replay divergence null on all (user graphs unregistered in playback — declared limit, see comparativa-807.md); batch==step-by-step; AC3 stale revision_conflict, closed session not_found, run cancelled at 112/60000 ticks quiesced, no agent dispatch in FixedUpdate. Browser: WebMCP PASS (796+797 focal, chromium-1260 explicit override), GUI PARTIAL (780 PASS; 768 paint FAIL x2 tile-layer-name timeout on this machine). Code Mode --program NOT_RUN (no OpenSandbox provider, fail-closed exit 9 observed). 50 harness assertions PASS, exit 0. Not closed: awaiting integration review.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD b27901203dfa tree 5832bebb7a57; closed via scripts/backlog-close.mjs 2026-12-31. TASK-807 integrated: rebased on origin/main 686ea66, head b279012 tree 5832bebb; gates quick+contracts PASS with receipts for that head/tree (contracts attempt1 stalled under parallel sandbox creation, attempt2 with RUST_TEST_THREADS=1 PASS, opensandbox-provider-tests REAL 16/16 = 5+11 executed); harness compare-807 50/50 PASS verdict PASS on rebased tree; GUI halves PASS fresh calm (768 full config 57.4s+22.3s load1 14.0 no parallel builds + 780 108s 7/7), WebMCP 796 PASS 13.4s + 797 PASS 12.9s; Code Mode --program smoke REAL with persistent provider 127.0.0.1:18089 PASS (11 mcp.call bridge, edit verified on disk); composed single-spec journey NOT_RUN honestly declared in comparativa-807.md (halves accredited separately); 768 under load remains flaky by the diagnosed fill-vs-reset race (owner TASK-768, not fixed here)
<!-- SECTION:FINAL_SUMMARY:END -->
