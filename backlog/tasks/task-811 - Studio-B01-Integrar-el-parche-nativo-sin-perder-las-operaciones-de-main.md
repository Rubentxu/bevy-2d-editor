---
id: TASK-811
title: Studio B01 | Integrar el parche nativo sin perder las operaciones de main
status: In Progress
assignee: []
created_date: '2026-12-31T17:17:43Z'
updated_date: '2026-12-31T22:26:01Z'
labels:
  - coord:claimed
  - studio-b01
  - studio-nativo
dependencies: []
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - docs/roadmaps/MASTER_ROADMAP.md
  - docs/studio-consolidacion/paridad/B01.md
priority: high
ordinal: 811000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en integración Rust. Reconciliar en rama aislada 0038a7e desde 89acb0a con 54024fa4d16fd214a09ae8c0200d7bc8df716da9 y revisar cualquier avance posterior. Tratar el cambio de prioridad en el plan maestro solo tras adopción. Mantener web y formatos.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y comparativa de ramas, arranque y resultados Rust. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Se identifican ambos árboles, conflictos y resolución. El binario abre una copia de Islas, mueve una entidad, deshace, guarda y vuelve a abrir.
- [ ] #2 En la misma revisión sprite.compose_export devuelve el segundo cuadro correcto y atlas.pack conserva dos piezas. El catálogo y sus pruebas siguen reconociendo ambas operaciones.
- [ ] #3 Control negativo. Retirar una operación en copia de prueba hace fallar la comprobación aunque Studio arranque. Una base distinta obliga a recalcular el delta.
- [ ] #4 Reconciliar también 8af863e7 y cualquier avance posterior. Verificar los casos de sprite y mapas de iluminación de TASK-798 y TASK-801 antes y después de incorporar el parche. Mantener el parche fuera del importador.
- [ ] #5 Verificar en la revisión candidata las filas activas de B01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar comparativa de ramas, arranque y resultados Rust y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: codex-studio-16
created: 2026-12-31T22:26:01Z

---

COORDINATION_EVENT_V1 {"actor":"codex-studio-16","at":"2026-12-31T22:13:04Z","claimId":"studio16-811","contractDigest":"sha256:02180ae18ca9244945ba80e2d8c966dd0f4742069fc462b1c2a1bcc328790d93","generation":1,"harness":"codex","id":"evt-eae2e31864544b678c75f9e47291c840","leaseUntil":"2027-01-01T00:03:04Z","originalStatus":"To Do","resources":["repo://Rubentxu/bevy-2d-editor/*"],"type":"CLAIM","v":1,"workingStatus":"In Progress"}

---
<!-- COMMENTS:END -->
