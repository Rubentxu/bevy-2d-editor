---
id: TASK-814
title: Studio B04 | Compartir la proyección de autoría con Play y el jugador
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:18:28Z'
updated_date: '2027-01-01T00:09:17Z'
labels:
  - studio-nativo
  - studio-b04
dependencies:
  - TASK-811
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/examples-bevy-harness/src/loader.rs
  - crates/editor-application/src/doctor/game_plan.rs
  - crates/editor-bevy/src/native_sprite_projection.rs
  - docs/studio-consolidacion/paridad/B04.md
priority: high
ordinal: 814000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en carga de escenas. Extraer la ruta productiva que usa el arnés. Preservar datos del modelo semántico y clasificar omisiones en game_plan. No añadir editores para los formatos leídos.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y matriz documento a World por ruta con caso de pérdida. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una escena con ID de origen, relaciones, capas, instancia, clip y rig_studio produce la misma identidad y vínculos en Play, arnés y jugador. Un elemento oculto sigue oculto.
- [ ] #2 El informe por destino diferencia metadatos editoriales, degradación visual y comportamiento obligatorio. Un proyecto incompleto sigue siendo guardable sin descartar datos.
- [ ] #3 Control negativo. Una instancia obligatoria no soportada bloquea su ejecución o entrega con ruta y campo. Una lista vacía por pérdida de datos no cuenta como éxito.
- [ ] #4 Probar dos raíces con hijos homónimos mediante composición Bevy 0.20.1. El ajuste parcial conserva la capa heredada. Antes de convertir identificar por campo pérdidas de capas, relaciones, identidad y overrides. Ready no certifica render.
- [ ] #5 Verificar en la revisión candidata las filas activas de B04 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar matriz documento a World por ruta con caso de pérdida y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2026-12-31T23:47:06Z

---

Claim: mcode-goal on branch mcode/task-814 from origin/main bb792a3. Scope: harness loader productive path, game_plan omission classification, document-to-World matrix. Reserve: examples-bevy-harness loader, game_plan, native_sprite_projection consumption only. No push/merge/close.

---

author: mcode-goal
created: 2027-01-01T00:09:16Z

---

Implementation candidate on mcode/task-814 (base bb792a3): 4798cf5 harness loader (OriginId, Child hierarchy by local_id, Visibility::Hidden, conversion preserves parents/layers/rig/instances, per-field audit), 510358d game_plan per-destination omissions + mandatory-instance negative controls, 9b94445 cross-route parity test (Play/harness/player, homonym roots, partial override), 73e1e51 fmt. Evidence per AC in docs/studio-consolidacion/paridad/B04.md (INT-B04). Focal tests PASS: loader 10, game_plan 9, parity 2; regressions: editor-application lib 218, gameplay-runtime 104, player_presentation 16, task569 2, bsn_codegen 4, play_scene_bsn 2. NOT_RUN: PipelineK gates (supervisor), GPU/offscreen ignored suites, BSN pixel proof, runtime instance composition/rig execution (classified, not faked). No push/merge/close; verifier must contrast independently.

---
<!-- COMMENTS:END -->
