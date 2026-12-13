---
id: TASK-61
title: 'Exportacion minima ejecutable: scene.rs compilado y ejecutado en el harness'
status: In Progress
assignee: []
created_date: '2026-12-12T23:26:04Z'
updated_date: '2026-12-13T02:56:49Z'
labels: []
dependencies:
  - TASK-57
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
