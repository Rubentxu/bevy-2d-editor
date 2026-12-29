---
id: TASK-761
title: Animar el rig en una ventana de pistas y poses
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:56Z'
updated_date: '2026-12-29T22:02:28Z'
labels:
  - estudios-2d
  - animación
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/RigStudioPanel.tsx
  - crates/editor-model/src/rig_studio.rs
  - crates/editor-bevy/src/wasm_rig_studio.rs
priority: high
ordinal: 761000
workflow_history:
  - at: '2026-12-29T10:45:56Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El tiempo necesita una vista propia del mismo rig. La proyección experimental depende del texto del DOM.

Reutilizar TASK-214, TASK-218, TASK-237, TASK-567. Punto de entrada en frontend/src/components/RigStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir Animación desde el rig de prueba preserva la selección. Generar walk dibuja doce pistas de rotación y la traslación de pelvis identificada como consulta. Reproducir, pausar, mover el cursor y volver conserva el clip.
- [ ] #2 rig.generate_walk_clip y rig.set_active_clip producen el mismo clip. Comparar la pose de la GUI con el muestreo Rust en 0, mitad y final con el mismo modo de bucle.
- [ ] #3 Usar datos tipados, sin analizar rótulos ni releer la escena por fotograma. Medir llamadas al puente durante 10 s y verificar que salir detiene la reproducción.
- [ ] #4 Cambiar idioma o renombrar un hueso no cambia la identidad de la pista. Los controles se identifican por nombre accesible y no por su texto traducido.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T20:40:43Z

---

Claim mcode/task-761 in /var/tmp/mcode-761 (base origin/main 6d7d2ac): implementing animation tracks/poses window, AC1-4.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 269c829acdc6 tree 430e34d97524; closed via scripts/backlog-close.mjs 2026-12-29. Rebased mcode/task-761 over origin/main e3cb6a1 (TASK-759): conflicts playwright.full.config.ts, RigStudioPanel.tsx (clipTimeRef neighbours: rigLayout TASK-759 + animationOpen/tracksView TASK-761 both kept), inventory.test.mjs resolved keeping both sides; full union measured 204 via inventory() (inventory.test.mjs 126/126), budget baseline refreshed by measured delta specs 294->295 configs 99->100 unref 83->84 (budget --check PASS). Dev WASM rebuilt on rebased tree (bld rust just wasm); Playwright focal playwright.task761.config.ts 2/2 (47.7s) incl AC3 10s bridge sample=100 getRigStudio=0 fk=0 tracks=0 sceneSnapshot=6 and play/pause/scrub/back-exit keeping clip, GUI vs set_active_clip parity sampled 0/mid/final, rename-stable track identity by accessible name; tsc --noEmit + lint ratchet OK. Receipts: bld rust pipelinek run pipelines/ci/quick.pipeline.kts PASS and pipelines/gates/contracts.pipeline.kts PASS for HEAD 269c829 tree 430e34d9 (contracts NOT_RUN opensandbox-provider-tests 0/16, TASK189_TEST_OPENSANDBOX_URL unset; first contracts attempt failed on stale copied-target fingerprint for editor-model, root-caused via touch+rebuild, no code defect). Pushed ff HEAD:main 269c829. Limit: ancillary task759 focal regression run terminated after bounded wait without output this round (761 focal+tsc+lint+contracts frontend-static-gates green on merged panel). HEAD 269c829acdc6758ba114dc4f353612e3cb71d480
<!-- SECTION:FINAL_SUMMARY:END -->
