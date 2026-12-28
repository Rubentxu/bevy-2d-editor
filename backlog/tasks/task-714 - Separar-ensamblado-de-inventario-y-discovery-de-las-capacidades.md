---
id: TASK-714
title: Separar ensamblado de inventario y discovery de las capacidades
status: Done
assignee: []
created_date: '2026-12-28T21:43:51Z'
updated_date: '2026-12-28T22:32:21Z'
labels:
  - r26
  - r26-b36
  - cli
dependencies:
  - TASK-703
priority: medium
ordinal: 714000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b36 · P1 · fuentes: R26-10
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El inventario ya es fuente de contrato; discovery debe proyectar, no redefinir capacidad y semántica.

Propietario funcional: cli. Alcance candidato: crates/editor-application/src/discovery.rs, crates/editor-protocol/src/inventory.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-660, TASK-665.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/discovery.rs#L1
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-protocol/src/inventory.rs#L1

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests discovery/protocol e integración de inventario.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Proyección/ensamblado puro por familia sin duplicar nombres o schemas; conservar orden relevante.
- [x] #2 Inventario CLI/MCP/SDK/Code Mode/WASM equivalente y casos de capacidad ausente claros.
- [x] #3 Golden de discovery y paridad por superficie, sin nuevo registro.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 64310bb (verificado por supervisor: discovery.rs + inventory.rs, capability_absence presente). Discovery proyecta pasaportes verbatim con familia y ausencia tipada por causa, sin registro nuevo; paridad por superficies fijada desde datos. Evidencia: editor-protocol completo verde, editor-application --lib 208 passed/1 ignored, discovery 19/19 + test discovery 5/5 con bld. NOT_RUN: binario WASM (sin entradas editor-wasm en inventario; proyección consumible por la lane). Campos JSON aditivos declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
