---
id: TASK-702
title: Entregar actuación mediante el puerto estrecho como recurso de World
status: Done
assignee: []
created_date: '2026-12-28T21:41:32Z'
updated_date: '2026-12-28T22:06:12Z'
labels:
  - r26
  - r26-b21
  - runtime
dependencies: []
priority: medium
ordinal: 702000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b21 · P1 · fuentes: R26-04
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El Player ya tiene ActuatorDeliveryPort; el bus aún consulta sesión ambiental y su fake tiene unimplemented.

Propietario funcional: runtime. Alcance candidato: crates/editor-bevy/src/actuator_bus.rs, crates/editor-bevy/src/ports_bridge.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-664, TASK-681.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/ports_bridge.rs#L212
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/actuator_bus.rs#L38

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests actuator_bus y paridad runtime nativo/WASM por contrato.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 World recibe puerto existente explícitamente; ninguna actuación necesita EditorSession universal.
- [x] #2 Fake mínimo, mismo impulso/evento y manejo de contención en Preview/Player/headless.
- [x] #3 Dos mundos no comparten estado ni registro; no repetir extracción decide_apply_impulse.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 6a5f76b (verificado en disco por supervisor: actuator_bus.rs + ports_bridge.rs). Puerto de actuación como Resource del World con instalación/entrega/drenaje explícitos por mundo y fake InMemoryActuatorDelivery; registro de avisos aislado por mundo (Local del sistema). Evidencia en worktree limpio (árbol compartido roto por WIP ajeno): actuator_bus 9 passed, actuator_parity 5 + apply_actuator_outputs_in_preview 5 passed, play-window bin 40 passed. Límite: llamadores ambientales legacy intactos fuera de alcance; la ruta explícita ya está priorizada.
<!-- SECTION:FINAL_SUMMARY:END -->
