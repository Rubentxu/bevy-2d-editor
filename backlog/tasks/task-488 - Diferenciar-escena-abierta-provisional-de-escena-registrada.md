---
id: TASK-488
title: Diferenciar escena abierta provisional de escena registrada
status: In Progress
assignee: []
created_date: '2026-12-26T10:02:37Z'
updated_date: '2026-12-26T11:32:28Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:frontend
  - clase:task
  - oleada:r10-backlog
dependencies: []
priority: medium
type: task
ordinal: 488000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-H · TASK-454,458,28. useScenes.ts:73–113 y useSceneHandlers.ts:785–808. Hipótesis de primer guardado y destino sintético. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-H y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Caracterizar Ctrl+S y Save As de documento inicial no persistido, pestaña provisional y escena registrada. Definir comportamiento y conservar cancelación
- [ ] #2 Una entrada provisional no se confunde con un destino persistido; cambio, rename y borrado verifican identidad del registro o resolución explícita
- [ ] #3 Tras guardar, pestaña y documento se reconcilian sin duplicación ni pérdida de dirty. Probar actualización fuera de orden; reusar lectura coherente
<!-- AC:END -->
