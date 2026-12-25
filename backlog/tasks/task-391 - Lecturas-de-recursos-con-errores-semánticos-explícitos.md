---
id: TASK-391
title: Lecturas de recursos con errores semánticos explícitos
status: Done
assignee: []
created_date: '2026-12-25T11:00:10Z'
updated_date: '2026-12-25T11:12:26Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - area:editor
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: high
type: task
ordinal: 391000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
scene_cli.rs:2276 usa read().unwrap_or_default(); caracterizar consumidor y distinguir fallo de lectura de vacío válido.
Ámbito: crates/editor-application/src/scene_cli.rs
Referencias: TASK-336, TASK-337
Verificación: tests focales de lectura y contrato CLI
Sucesora residual de TASK-336, TASK-337 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
Coordinar con la de complejidad del CLI: ambas tocan scene_cli.rs; no ejecutar concurrentemente sobre ese fichero.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Lectura fallida no devuelve éxito engañoso; error canónico conserva causa útil.
- [x] #2 Fichero vacío válido mantiene su contrato; CLI y SDK afectados preservan salida y códigos.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_cli 7/7 en verde sobre 504b366. Ilegible -> invalid_input exit 5 con causa IO y nada persistido; vacio valido conserva exit 0 ok:true verbatim. Consumidor: AssetImportBatch->import_batch (SDK intacto).
<!-- SECTION:FINAL_SUMMARY:END -->
