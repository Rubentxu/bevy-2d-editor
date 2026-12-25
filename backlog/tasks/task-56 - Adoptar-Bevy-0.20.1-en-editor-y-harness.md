---
id: TASK-56
title: Adoptar Bevy 0.20.1 en editor y harness
status: Done
assignee: []
created_date: '2026-12-12T23:25:51Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
type: task
ordinal: 56000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: el editor y el harness examples-bevy-harness compilan sobre Bevy 0.20.1 y el recorrido cargar, editar, Play, Stop y guardar se conserva sobre la escena representativa. Se coordinan los dos consumidores directos de Bevy (editor-bevy y harness), se conserva el formato JSON/identidad de escenas y el tratamiento de shaders, eventos y orden Z sigue la guia oficial de migracion 0.19->0.20. Anclas: dependencias bevy en crates/editor-bevy/Cargo.toml y corriente del harness; crates/editor-bevy/src/preview_runtime.rs. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-01.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Editor y harness compilan sobre Bevy 0.20.1 (lockfile) y el recorrido cargar/editar/Play/Stop/guardar funciona sobre la escena representativa. *(Verificado: bevy 0.20.1 en editor-bevy y harness, lockfile fijado; baseline-cycle 4/4, e2e-game-creation 2/2, smoke 4/4 en local y cohorte Playwright verde en CI.)*
- [x] #2 El formato JSON y la identidad de escenas no cambian; el corpus y los escenarios canónicos existentes siguen verdes. *(Verificado: cero .json en el diff; corpus BSN y sample canonico verdes en local y CI.)*
- [x] #3 Shaders, eventos y orden Z tratados segun la guia de migracion 0.19->0.20 en el codigo alcanzado, evidenciado por tests de preview/exportacion afectados. *(Verificado con residual honesto: sintaxis bsn_list 0.20 y Transform con tipos reales en bsn_codegen; observers custom intactos verificados en fuentes 0.20.1; shaders no existen en repo (sin .wgsl); orden Z sin cambio porque el JSON no tiene campo z — especificarlo exigiria cambio de formato, fuera de alcance.)*
- [x] #4 Verificacion proporcional verde: tests Rust de los crates Bevy afectados y build frontend/WASM sin regresiones. *(Verificado: cargo test workspace 1408 en local; CI 13/13 tras fixes de integracion — assertion archcheck A2 a 0.20.1 y perfil dev optimizado (opt-level 1 + line-tables-only) que baja el WASM gzip de 26,95 a 16,49 MB sin tocar el presupuesto de 25 MB.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-56)**: bump coordinado 0.19 -> 0.20.1 en editor-bevy y examples-bevy-harness; correcciones de guia solo en codigo alcanzado (bsn_codegen). Dialecto .bsn propio intacto.
- **Evidencia**: workspace 1408 tests local; check wasm32 (incl. comando exacto CI) verde; build:wasm y Playwright de recorrido verdes local y en CI; CI fallo inicial por assertion A2 (0.19) y por presupuesto WASM — ambos corregidos: A2 actualizada y perfil dev del workspace optimizado (WASM 26,95 -> 16,49 MB gzip, presupuesto intacto). Causa raiz del presupuesto: sin [profile.dev] en workspace, CI compilaba con debuginfo completa heredada de config local ausente en runners.
- **Residuales**: Sprite.image desde Sprite2D.asset es TASK-57; campo Z de autoria si se quiere orden determinista; writer BSN nativo para dialecto propio (ADR-0010); [profile.dev] aplica tambien a cargo test nativo (misma estrictud, compilacion algo mas lenta).
- **Merge**: PR #249 squash `9a4b0ad` en `origin/main`; CI 13/13 pass.
