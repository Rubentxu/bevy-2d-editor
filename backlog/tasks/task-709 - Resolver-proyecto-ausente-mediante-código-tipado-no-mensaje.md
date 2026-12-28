---
id: TASK-709
title: Resolver proyecto ausente mediante código tipado, no mensaje
status: Done
assignee: []
created_date: '2026-12-28T21:42:55Z'
updated_date: '2026-12-28T22:38:04Z'
labels:
  - r26
  - r26-b11
  - frontend
dependencies:
  - TASK-700
priority: medium
ordinal: 709000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b11 · P1 · fuentes: R26-15
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
isNoSavedProjectError compara literalmente project.json not found; usar enum ErrorCode existente.

Propietario funcional: frontend. Alcance candidato: crates/editor-model/src/, crates/editor-protocol/src/dispatch_error.rs, frontend/src/hooks/useSceneHandlers.ts. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-336, TASK-542.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L448

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Golden de ErrorCode/dispatch_error, proof frontend y spec TASK-542.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ausencia, corrupción y error IO se discriminan por código estable y no se confunden.
- [x] #2 Compatibilidad antigua solo si falta código; UX de Load sin proyecto ofrece siguiente acción.
- [x] #3 Golden contrato y consumidor preservan wire y localización de texto.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 76d2960 (verificado por supervisor: 7 ficheros, código no_saved_project presente). Discriminación por código estable con JSON tipado y textos históricos intactos; frontend ramifica por código y solo cae al texto legacy sin código; toasts muestran mensaje humano. Evidencia: error_code 4 passed, editor-protocol --locked verde (wire_contract +1 línea exacta), cargo check wasm32 --lib Finished, quick PASS completo, tsc exit 0. NOT_RUN declarado: spec Playwright task542 (exige build WASM + navegador; el rerun de TASK-697 en curso cubre la lane de navegador). Los hunks ajenos de lib.rs quedaron fuera del commit.
<!-- SECTION:FINAL_SUMMARY:END -->
