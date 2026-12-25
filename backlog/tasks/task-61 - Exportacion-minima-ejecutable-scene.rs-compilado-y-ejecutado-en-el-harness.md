---
id: TASK-61
title: 'Exportacion minima ejecutable: scene.rs compilado y ejecutado en el harness'
status: Done
assignee: []
created_date: '2026-12-12T23:26:04Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-57
type: task
ordinal: 61000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: generar una escena minima (imagen, transformacion, color y anchor) cuyo scene.rs compile y se ejecute realmente en el harness examples-bevy-harness existente. Hoy la UI solo descarga el archivo sin compilarlo. El modulo que recibe el consumidor es el generado por el exportador (un golden de texto o un ejemplo manuscrito no demuestran la garantia) y los avisos de lo no soportado llegan al usuario via ExportWarning/UI. Depende de B20-02. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-06.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Exportar una escena minima con imagen, transformacion, color y anchor genera un scene.rs que compila en el harness Bevy.
- [ ] #2 El harness ejecuta la escena generada y la entidad muestra imagen, transformacion, color y anchor esperados.
- [ ] #3 Lo que queda fuera del subconjunto soportado se muestra como avisos visibles en la UI de exportacion, no oculto en una estructura devuelta.
- [ ] #4 El artefacto verificado es el modulo realmente generado por el exportador, reutilizando el harness existente sin crear otro andamiaje.
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-61)**: el pinning test formatea la salida del exportador con rustfmt nativo en el propio test (el exportador corre en WASM y no puede invocar rustfmt); el consumidor es el modulo realmente generado compilado en examples-bevy-harness.
- **Evidencia**: escena minima (imagen, transform, color, anchor) compilada y ejecutada en el harness; avisos de subconjunto visibles en la UI de exportacion; CI 13/13 en PR #257 (incluido gate dedicado).
- **Merge**: PR #257 squash `47ff251` en `origin/main`.
