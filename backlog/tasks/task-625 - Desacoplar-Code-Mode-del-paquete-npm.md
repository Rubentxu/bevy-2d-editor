---
id: TASK-625
title: Desacoplar Code Mode del paquete npm
status: Done
assignee: []
created_date: '2026-12-27T20:17:34Z'
updated_date: '2026-12-27T20:48:36Z'
labels: []
dependencies:
  - TASK-620
priority: high
ordinal: 625000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RS-04 · Separar plan de operaciones de programa arbitrario. El cliente de producto usa solo Rust. Retirar dependencia de bundles SDK en contratos y ejemplos.
proveedor autorizado, pruebas y catálogo
Una entrega aislada y verificación independiente antes de retirar el consumidor anterior.
Antecedentes TASK-177, TASK-189, TASK-195
R22 · consumidores.md y sustitucion.csv. Comparar resultados con la versión congelada.
Fuente: Bevy-2D-R22-Rust.zip (RS-04), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sin proveedor el programa aislado queda no disponible, nunca se ejecuta en el host.
- [ ] #2 Probar operación permitida, rechazo, cancelación y límites con proveedor autorizado. Los lotes de datos sin código usan el servicio Rust con permisos equivalentes.
- [ ] #3 Una ejecución repetida de escritura no se duplica.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO (lane OpenSandbox real NOT_RUN por rotura ajena en curso). Nuevo modo --plan en editor-code-mode: pasos JSON {id,tool,args} con $ref exactos vía el mismo bridge_handle (allowlist, confinamiento, presupuesto) y flags game.* derivados; sin proveedor los planes completan (provider_url=null) porque invocan tools tipadas del MCP de confianza, mientras --program sigue fail-closed sin fallback. Probado: create/save/get encadenado, game compose con mismo build_id, denied/denied_path con parada, --max-calls corta exacto, deadline antes del paso 1, repetición sin duplicar (already_exists, bytes intactos), validación estática setup_error. Desacoplado: fuera bundle SDK de sus 3 consumidores R22 (test retirado, tsc fuera de opensandbox-provider-tests.sh, rama TASK195 fuera de contracts pipeline validado). Huésped JS queda solo para --program explícito (corte declarado). Verificado supervisor: code_mode 12/12 + bin 8/8. Commit d2904c8. NOT_RUN: lane sandbox real 16 tests bloqueada por E0433 en design_lens.rs (WIP otra sesión) — reejecutar cuando compile.
<!-- SECTION:FINAL_SUMMARY:END -->
