---
id: TASK-792
title: Verificar los ocho niveles del paquete Linux tras editar un recurso
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:05Z'
updated_date: '2026-12-31T10:43:54Z'
labels:
  - estudios-2d
  - lumi
  - agent-first
dependencies:
  - TASK-789
  - TASK-791
  - TASK-768
references:
  - examples/lumi/campana/gravedad/README.md
  - examples/lumi/campana/run-campana.mjs
  - crates/gameplay-runtime/src/campaign.rs
priority: high
ordinal: 792000
workflow_history:
  - at: '2026-12-29T10:46:06Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El 8/8 del runner encadena procesos externos. La regresión de estudios debe llegar al juego distribuido bajo gravedad sin depender del editor.

Reutilizar TASK-569, TASK-590, TASK-598, TASK-599, TASK-638, TASK-640. Punto de entrada en examples/lumi/campana/gravedad/README.md.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Editar un recurso de nivel por GUI y por agente en copias equivalentes. Construir y descomprimir en una ruta nueva sin editor y comprobar la revisión modificada.
- [ ] #2 Con entradas reproducibles contrastar los ocho niveles y las transiciones internas, salto, plataformas, enemigos o contactos presentes, coleccionables, cámara, animación, sonido, HUD, pausa, derrota, reinicio, victoria y guardado. Registrar ausencias por nivel.
- [ ] #3 Probar restauración tras reiniciar proceso y comparar checkpoints por identidad. Un caso sin evidencia no pasa. La prueba humana de TASK-638 permanece separada.
- [ ] #4 Una comprobación deliberadamente fallida en un nivel debe impedir declarar éxito global aunque exista una victoria local anterior.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T11:52:01Z

---

Claim: mcode/task-792 worktree /var/tmp/mcode-792 reserved by mcode-goal implementer; base origin/main 18a1b1e

---

created: 2026-12-30T12:22:03Z

---

Worker evidence (not closed; supervisor integrates with PipelineK receipts): branch mcode/task-792 commits 068a675 claim, 89213b8 Rust domain package_verification + bin (10/10 unit tests; lib suite 95/95), 69a211b GUI Playwright spec (1 passed 39.2s: Inspector edit pickup_1 x -180->-172, Ctrl+S, backup export), 4c0e2ac harness+evidence+README, bbb7fe2 prettier. Full package run node scripts/validar-campana-792.mjs (66s): agent edit revision 56b298b3->18c42d17 in package, GUI equivalent (load snapshot identical; semantic identical beyond GUI-materialized Sprite2D material_* defaults), packaged player 8/8 win/defeat/restart, chain 8 RESULT+7 ADVANCE+COMPLETE 8/8, restore after process restart pass (save+nivel5 checkpoints identical via Rust comparator), deliberate nivel-3 failure blocks global (counterfactual fail). Rust report counts pass=71 fail=0 not_run=24 absent=17 of 112, verdict partial (camera/hud/pause NOT_RUN headless; animation/sound ABSENT all levels; platforms ABSENT nivel-7). TASK-638 human playtest remains separate NOT_RUN. Integration note: lib.rs union with TASK-789 first_divergence exports expected.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 0cfdd8aa3e8a tree e03f78fe5080; closed via scripts/backlog-close.mjs 2026-12-31. HEAD 0cfdd8aa3e8a9c397f93488902d88a42f0c94fe6 treeKey e03f78fe50800b3796a75c4b9defec965398ed58b6a895d5d55ebb2963d66c22; quick SUCCESS run-1798701503-3730783-5fec57271c31d745 + contracts SUCCESS intento 3 run-1798711825-3378172-c88136c5c2fca28a (RUST_TEST_THREADS=1 en reintentos por EAGAIN de carga en lane opensandbox); lane opensandbox REAL 16/16 (generators 5 + code_mode 11); partial honesto de la tarea: not_run=24/absent=17 dominio TASK-638
<!-- SECTION:FINAL_SUMMARY:END -->
