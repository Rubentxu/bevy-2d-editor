---
id: TASK-780
title: Editar un grafo a pantalla completa y localizar su efecto en juego
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:02Z'
updated_date: '2026-12-30T02:24:55Z'
labels:
  - estudios-2d
  - lógica
  - agent-first
dependencies: []
references:
  - frontend/src/components/LogicGraphEditor.tsx
  - frontend/src/components/RecipePicker.tsx
  - crates/editor-bevy/src/logic_graph.rs
priority: high
ordinal: 780000
workflow_history:
  - at: '2026-12-29T10:46:02Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El grafo requiere paleta, lienzo y propiedades propios. Un nodo visible no acredita su efecto.

Reutilizar TASK-593, TASK-595, TASK-596, TASK-615. Punto de entrada en frontend/src/components/LogicGraphEditor.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir desde un actor, añadir una regla de movimiento y volver conservando nodo y encuadre. Seleccionar una activación lleva al sensor y actuador correctos.
- [ ] #2 Reproducir la receta con logic.apply_command, logic.validate y logic.bind y comparar la acción observable de la misma entidad en Play y Player.
- [ ] #3 Puente degradado o nodo incompatible informa el destino, conserva el último grafo y evita sondeos fallidos repetidos. Verificar reconexión.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T22:45:29Z

---

Claim: mcode/task-780 en /var/tmp/mcode-780 (origin/main e1674df). Implementador delegado. Alcance AC1-3: grafo pantalla completa, receta movement via logic.*, puente degradado. Sin push/cierre.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 8fd89cb07865 tree 0e12adc7441c; closed via scripts/backlog-close.mjs 2026-12-30. rebased ff on origin/main 7e333c2; focal playwright.task780 1 passed 7/7 attempts; rust logic_recipes 7/7 logic_state 18/18 logic_graph 18/18 play-window parity 2/2; budget --check PASS specs299 rust249 configs104; inventory.test 126/126; bld rust pipelinek quick+contracts SUCCESS receipts head=8fd89cb tree=0e12adc (opensandbox NOT_RUN 0/16); pushed ff HEAD:main=8fd89cb
<!-- SECTION:FINAL_SUMMARY:END -->
