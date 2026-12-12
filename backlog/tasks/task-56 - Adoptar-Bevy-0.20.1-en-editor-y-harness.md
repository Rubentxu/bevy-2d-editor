---
id: TASK-56
title: Adoptar Bevy 0.20.1 en editor y harness
status: In Progress
assignee: []
created_date: '2026-12-12T23:25:51Z'
updated_date: '2026-12-12T23:33:15Z'
labels: []
dependencies: []
ordinal: 56000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: el editor y el harness examples-bevy-harness compilan sobre Bevy 0.20.1 y el recorrido cargar, editar, Play, Stop y guardar se conserva sobre la escena representativa. Se coordinan los dos consumidores directos de Bevy (editor-bevy y harness), se conserva el formato JSON/identidad de escenas y el tratamiento de shaders, eventos y orden Z sigue la guia oficial de migracion 0.19->0.20. Anclas: dependencias bevy en crates/editor-bevy/Cargo.toml y corriente del harness; crates/editor-bevy/src/preview_runtime.rs. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-01.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Editor y harness compilan sobre Bevy 0.20.1 (lockfile) y el recorrido cargar/editar/Play/Stop/guardar funciona sobre la escena representativa.
- [ ] #2 El formato JSON y la identidad de escenas no cambian; el corpus y los escenarios canónicos existentes siguen verdes.
- [ ] #3 Shaders, eventos y orden Z tratados segun la guia de migracion 0.19->0.20 en el codigo alcanzado, evidenciado por tests de preview/exportacion afectados.
- [ ] #4 Verificacion proporcional verde: tests Rust de los crates Bevy afectados y build frontend/WASM sin regresiones.
<!-- AC:END -->
