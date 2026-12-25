---
id: TASK-99
title: >-
  Demostrar con Playwright que el editor es profesional: cobertura completa y
  veredicto evidenciado
status: Done
assignee: []
created_date: '2026-12-14T21:40:23Z'
updated_date: '2026-12-25T09:19:20Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: feature
ordinal: 99000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Mision del goal activo: producir la evidencia completa que permita afirmar con honestidad que el editor es profesional, digno de admiracion y con un UX logrado, o declarar los huecos exactos. Regla del operador (2026-12-14): TODO el trabajo queda definido en Backlog como tareas con AC antes de ejecutarse; nada se implementa sin su tarea. Primera entrega: inventario de cobertura (161 specs mapeados a CI/configs, rotos conocidos clasificados ejecutandolos, auditoria de patrones flake por clase, superficies sin cubrir). De ese inventario nacen las tareas hijas (rescates/borrados, endurecimiento, recorridos ausentes, residuos) antes de cualquier implementacion. Estado de partida: 161 specs en frontend/tests, 45 pasos Playwright en CI, backlog sin abiertas, re-walk UX3 en verde. Huecos conocidos: auto-layer, hierarchy-badges, hierarchy-logic-actions, ai-panel-v2, onboarding-no-duplicate, menu-visibility, keyboard-shortcuts, delete-key fuera/roto en CI; sesion humana TASK-42 NOT_RUN; residuos Escape-Inspector, undo/dirty de pintado, clic en TileCanvas, Auto/IntGrid sin ruta GUI.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El 100% de los specs existentes corre en CI o fue borrado con justificacion registrada en su tarea
- [ ] #2 Cada recorrido principal tiene gate Playwright verde determinista en ejecuciones repetidas sobre la misma revision
- [ ] #3 El inventario de recorridos no tiene superficies sin cubrir
- [x] #4 Accesibilidad verificada por teclado completo y axe sin violaciones criticas fuera de deuda confesada
- [x] #5 Revision visual de capturas por recorrido sin defectos abiertos
- [x] #6 Backlog sin tareas abiertas y residuos corregidos o fuera del alcance declarado
- [ ] #7 Re-walk independiente final con cero fricciones demostradas; veredicto afirmativo solo con las 7 evidencias
<!-- AC:END -->

## Evidencia de estado (supervisor, 2026-12-16)
- Matriz regenerada desde pipelines/ci/full.pipeline.kts via --list: 164 specs, 97 en pipeline bloqueante, 7 perf-* en pipelines/maintenance/performance.pipeline.kts, ~61 fuera de todo pipeline -> derivadas TASK-125/126/127.
- Re-walk independiente (solo lectura, en solitario): smoke 39 passed, TASK-42 16 passed, TASK-28 58 passed, sin reintentos. Unica friccion (c): deuda axe color-contrast ya confesada (regla activa, filtro acotado). Inspeccion visual de artefactos TASK-32: posible desborde de inputs Transform2D en dark-full.png/light-full.png; CONFIRMADO en vivo el 2026-12-16 regenerando dark-full.png: los inputs translation/rotation/scale de editor.Transform2D desbordan la tarjeta hacia la derecha (defecto abierto real, no artefacto viejo). Trasladado a TASK-128 (fix delegado). El primer gate completo fallo en import-dialog S2 (sh-6); en focal en solitario pasa 4/4 -> flake bajo carga, se relanza el gate tras TASK-128.
- TASK-125 y TASK-126 integrados en main local; TASK-127 en curso. Veredicto contra los 7 AC tras cableado + gate completo.

## VEREDICTO FINAL (supervisor, 2026-12-16) — NO afirmativo

Respuesta honesta a "tenemos un editor profesional": **todavia no se puede afirmar**. La evidencia Playwright demuestra un producto funcionalmente completo y estable en focal, pero quedan huecos exactos:

### Por AC
- #1 NO (casi): de 163 specs existentes, 162 corren en algun pipeline PipelineK local (156 en el bloqueante full + 6 perf-only en el pipeline de performance; perf-source-bridge-envelope corre en ambos). 1 borrado justificado (debug-schema, sonda sin aserciones). 1 EXCLUIDO con bug de producto registrado: code-export (test 1) bloqueado por el error de consola "refreshGraph failed: No logic graph open" que ensucia su asercion zero-error; spec endurecido y estricto, listo para cablear al corregir ese logging. Sin ese spec en pipeline, el 100% estricto no se cumple.
- #2 NO: el gate completo PipelineK no se demostro verde determinista bajo las condiciones actuales del host. Tres corridas completas/reanudadas cayeron en TRES steps preexistentes distintos (import-dialog S2, task116 timeout 180s en poll de creacion, task117), todos verdes en focal en solitario (4/4, 1/1, 1/1) y con los 5 steps nuevos verdes en solitario en el arbol final (285 tests). Causa: contencion externa del host (carga 4-9 por otras sesiones del operador + Brave), clase ya calibrada en TASK-121. Los recorridos principales (smoke/task42/task28) si tienen verde repetido (re-walk independiente: 39+16+58 sin reintentos).
- #3 NO por la misma exclusion unica de #1 (code-export). Resto de superficies del inventario cubiertas.
- #4 SI (automatizado): teclado completo verde via TASK-42 (16 passed en re-walk); axe sin criticas fuera de la deuda confesada de contraste (regla color-contrast `serious` activa en cohort, filtro acotado y declarado desde TASK-32).
- #5 SI tras correccion: la revision visual encontro UN defecto abierto (desborde de inputs editor.Transform2D), corregido en TASK-128 y verificado en capturas regeneradas dark/light. Sin otros defectos abiertos en los artefactos revisados (baselines limpios).
- #6 SI al cierre de esta tarea: backlog a cero abiertas; residuales declarados abajo.
- #7 NO: el re-walk independiente evidencio fricciones — (c) deuda axe de contraste y el defecto visual de Transform2D (ya corregido). "Cero friccion demostrada" no se sostiene tal cual.

### Residuales declarados (fuera del alcance de cierre, con evidencia)
1. code-export fuera del pipeline por bug de logging de producto (refreshGraph sin grafo abierto). Fix pequeno en useLogicGraph; el spec ya quedo estricto y cableable.
2. Deuda axe color-contrast (serious): nodos .kbd-hint 4.08:1 vs 4.5:1 y afines en command palette; regla activa, deuda acotada TASK-32.
3. Sesion humana de teclado TASK-42: NOT_RUN (solo automatizado).
4. code-editor: 3 tests con skip condicional por condiciones de montaje CM6 en la cohorte.
5. Determinismo del gate completo bajo carga externa del host: requiere corrida con la maquina libre de sesiones ajenas para demostrar el verde completo repetido.
6. policy-guard sin equivalente local (necesita PR + token de forge); GitHub queda como almacen de codigo sin Actions por norma del operador.

### Sintesis
El editor ejecuta de punta a punta recorridos reales (crear/editar/animar/preview/persistir/exportar superficies endurecidas) con 162 specs en pipelines locales y verdes focales repetidos. Para afirmar "profesional sin reservas" faltan: cablear code-export tras el fix de logging, saldar la deuda de contraste, ejecutar la sesion humana de teclado y demostrar el gate completo verde con el host en reposo. Veredicto: **profesional en lo funcional; no afirmable en abstracto todavia**.
