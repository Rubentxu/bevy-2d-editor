---
id: TASK-483
title: Centralizar disponibilidad y diagnóstico de lectura de lógica
status: In Progress
assignee: []
created_date: '2026-12-26T10:01:57Z'
updated_date: '2026-12-26T11:15:28Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:frontend
  - clase:task
  - oleada:r10-backlog
dependencies: []
priority: high
type: task
ordinal: 483000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-C · TASK-455,459,340. engine-bridge.ts:62–127,1212–1240 y useLogicGraph.ts:197–253. Tres hooks montados simulan seis errores al faltar un export. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-C y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ausencia real de get_logic_graph, get_logic_log_state y descriptors se representa por capacidad con una causa agregada y sin errores repetidos desde hooks
- [ ] #2 App, inspector y editor observan la misma salud; distinguir vacío legítimo, no disponible y fallo. Al reconectar recuperar sin publicar dato antiguo, conservar edición de escena
- [ ] #3 Extender matriz de TASK-459 a esos exports y verificar conteo de avisos y acción efectiva con WASM real. Reusar helpers Gateway sin segundo catálogo manual
<!-- AC:END -->
