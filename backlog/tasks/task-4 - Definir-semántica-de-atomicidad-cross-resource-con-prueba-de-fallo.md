---
id: TASK-4
title: Definir semántica de atomicidad cross-resource con prueba de fallo
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:53Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-0
dependencies:
  - TASK-3
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H0.04
type: task
ordinal: 4000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
La UI puede decir honestamente qué es transaccional y qué no; evita prometer rollback falso.

## Evidencia real requerida
Integración Rust/WASM en workspace temporal con fallo de escritura simulado y revisión de estado persistido.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-model/src/transaction.rs#transaction

Clave de migración: H0.04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Caso de prueba con dos recursos y fallo en el segundo define comportamiento observable (all-or-nothing o partial explícito).
- [x] #2 Recibo y UI representan applied/failed/remaining sin ocultar mutaciones anteriores.
- [x] #3 Se selecciona la implementación mínima que mantiene datos y compatibilidad.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre (PR #208, merge 7c5a32a, CI 12/12): semántica adoptada = parcial explícito + reintento, SIN rollback en el path WASM (apply-and-record de TASK-3 formalizado; ADR-0032 permite declarar partial-failure donde no hay prepare/commit multi-recurso, y el rollback del kernel obligaba a reabrir TASK-3). AC1: dos recursos reales probados en navegador — (a) approve: fallo en op 2/3 deja op1 aplicada/registrada y restaura fallida+cola en pending; (b) save_scene: body persistido en OPFS y project.json stale si su escritura falla (stub de opfs_save_file solo en project.json, aserciones sobre OPFS real vía opfs_load_file, dirty activo y recuperación). AC2: todos los caminos de approve emiten recibo {applied(count), applied_indices, failed{index,error}|null, remaining real|null} —incluidos rechazos pre-dispatch y JSON de índices inválido—, conservando la causa textual que asertan los specs; la UI refresca el pending restaurado tras error, el poll de 5 s ya no borra el error mostrado y el panel lo pinta aunque haya pending. AC3: mínima compatible (`applied` sigue count; PartialApplyReceipt del kernel queda divergente y solo documentado como no usado por WASM). Hallazgos destapados por la CI y corregidos en la misma PR: (1) bug latente de cableado — EditorGateway leía window.scene_* que el bridge nunca asigna (el panel jamás pudo listar pending reales); ahora cae a los nombres planos del bridge. Mismo patrón latente sin corregir en ApplyBackPanel.tsx:95-99 (fuera de alcance). (2) El parámetro ?skip-onboarding=1 usado por 12 specs no está implementado en src/ (solo skip-welcome); el spec usa el descarte por botón propio como los specs hermanos. Revisión goldfish: CONFIRMADO tras aplicar sus 3 correcciones (recibo ante JSON inválido, poll preserveError, dirty determinista). Evidencia local: cargo fmt limpio, cargo check wasm32 editor-wasm exit 0, cargo test editor-model transaction 14/14; E2E en CI (paso domain con ambos specs).
<!-- SECTION:NOTES:END -->
