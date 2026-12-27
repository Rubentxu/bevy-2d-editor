---
id: TASK-620
title: Crear y reabrir una escena desde un consumidor Rust externo
status: Done
assignee: []
created_date: '2026-12-27T20:16:49Z'
updated_date: '2026-12-27T20:37:43Z'
labels: []
dependencies: []
priority: high
ordinal: 620000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RS-01 · Usar tipos y servicios públicos. Extraer una operación compartida con GUI solo donde haya duplicación real.
editor-model y editor-application
Una entrega aislada y verificación independiente antes de retirar el consumidor anterior.
Antecedentes TASK-192, TASK-392, TASK-506
R22 · consumidores.md y sustitucion.csv. Comparar resultados con la versión congelada.
Fuente: Bevy-2D-R22-Rust.zip (RS-01), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear, editar, guardar y reabrir sin Node, sin proceso hijo y sin render.
- [ ] #2 Un cambio con revisión antigua no escribe nada. El mismo caso por GUI conserva semántica y deshacer.
- [ ] #3 Comparar las 75 entradas y clasificar cada una como cubierta, por verificar o retirada con razón.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Crate aislado examples/rust-consumer (workspace propio, sin miembros añadidos) con run_scenario tipado in-process sobre editor-model+editor-application (default-features=false, árbol sin Bevy verificado cargo tree -i bevy vacío). Crea/edita/guarda/reabre escena con instancia nueva de SceneService comparando bytes canónicos e identidad (scene_id rs01-main, OK); RevisionConflict en edición/save obsoletos con bytes intactos; undo por edición inversa restaura bytes exactos. Offline y desde cwd ajeno OK; copia en /tmp compila. GUI real en navegador NOT_RUN declarado (binario sin Bevy; semántica del store compartida verificada). MATRIZ-75 clasifica las 75 entradas de sustitucion.csv (7/65/3). Verificado supervisor: tests 2/2. Commit c2b4ebd.
<!-- SECTION:FINAL_SUMMARY:END -->
