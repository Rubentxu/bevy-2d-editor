---
id: TASK-787
title: Saltar de un diagnóstico al recurso y verificar la corrección
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:04Z'
updated_date: '2026-12-31T07:01:18Z'
labels:
  - estudios-2d
  - diagnóstico
  - agent-first
dependencies: []
references:
  - frontend/src/components/ValidationCenter.tsx
  - frontend/src/components/ConsoleTab.tsx
  - crates/editor-application/src/doctor/asset.rs
  - crates/editor-application/src/doctor/motion.rs
priority: medium
ordinal: 787000
workflow_history:
  - at: '2026-12-29T10:46:04Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Una consola sin destino obliga a reconstruir la causa entre estudios.

Reutilizar TASK-68, TASK-84, TASK-230, TASK-382. Punto de entrada en frontend/src/components/ValidationCenter.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En validación abrir el recurso por referencia y regresar al mismo diagnóstico. Cubrir una textura perdida y un vínculo de movimiento roto.
- [ ] #2 La consulta agéntica y la vista muestran el mismo código, recurso, revisión y causa. Revalidar solo lo afectado y retirar el aviso corregido.
- [ ] #3 Una respuesta anterior no resucita un aviso. Sin recurso resoluble se conserva el diagnóstico copiable y no se abre otra entidad.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T11:19:23Z

---

Claim: mcode-goal implements TASK-787 on branch mcode/task-787 (worktree /var/tmp/mcode-787); do not touch.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD f3b134330ccb tree 02b2db573f85; closed via scripts/backlog-close.mjs 2026-12-31. Integrator rebase on origin/main ebef5c5, HEAD f3b134330ccb tree 02b2db573f85: quick PASS (run-1798697795-2042880-f436a550358cafe9) + contracts PASS (run-1798699459-2774034-308962fb54133b6d), receipts valid for this HEAD+tree; focal on rebased tree: Rust doctor 30 + task787_diagnostic_identity 4 PASS, node validation-center proof 56 assertions PASS, Playwright task787 focal 2/2 PASS; opensandbox-provider-tests lane NOT_RUN (0/16 executed, TASK189_TEST_OPENSANDBOX_URL not set), never counted PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
