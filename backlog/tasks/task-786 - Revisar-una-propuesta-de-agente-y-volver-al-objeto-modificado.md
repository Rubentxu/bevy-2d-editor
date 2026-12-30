---
id: TASK-786
title: Revisar una propuesta de agente y volver al objeto modificado
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:04Z'
updated_date: '2026-12-30T04:25:25Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - frontend/src/components/PlaygroundPanel.tsx
  - frontend/src/components/ChangeWorkbenchPanel.tsx
  - frontend/src/components/AIAssistantPanel.tsx
priority: high
ordinal: 786000
workflow_history:
  - at: '2026-12-29T10:46:04Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Playground, asistente y Workbench deben permitir seguir una misma operación sin reescribirla ni confiar en un mensaje de éxito.

Reutilizar TASK-269, TASK-498, TASK-508, TASK-560. Punto de entrada en frontend/src/components/PlaygroundPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En la ventana de agente seleccionar una entidad, previsualizar cambios con diferencias por componente y saltar al objeto. Rechazar mantiene el estado inicial.
- [ ] #2 Aplicar con change_set.preview y change_set.apply, contrastar con lectura independiente. Indicar capacidad, revisión, permisos, coste en llamadas y error recuperable.
- [ ] #3 Al cambiar de sesión o alterar el documento entre revisión y aceptación, la propuesta caducada no escribe. Sin proveedor de IA, permitir el recorrido declarativo.
- [ ] #4 La propuesta declara alcance y la ruta autorizada. En Code Mode probar cancelación y denegación de escritura fuera de ámbito con el aislamiento existente. El código arbitrario no se ejecuta en el bucle de Bevy.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 7ebccfda8f23 tree e9b6571ce6de; closed via scripts/backlog-close.mjs 2026-12-30. Rebased ff origin/main 9a2f53c..7ebccfd (926e704,419de9e,7670516,db5ea59,428f5cc,e8c6ac7 + 9e3d010 inventory-union specs301/rust250/node35/configs106/full210/quick35 + 7ebccfd lint root-fix). Re-verified @7ebccfd: WASM dev rebuilt; playwright task786 3/3 (AC1 preview-diffs/jump/reject, AC2 apply+independent-read receipt 4 calls, AC3 expiry); pending_change_set 20/20; changeset_service 12/12; node-proofs CHANGESET-VERIFICATION PASS 21; inventory.test.mjs 126/126; budget --check PASS. Commands: bld rust just wasm; npx playwright test --config=playwright.task786.config.ts; bld rust cargo test focales; node tools/pipeline-inventory/node-proofs.mjs --profile quick.
<!-- SECTION:FINAL_SUMMARY:END -->
