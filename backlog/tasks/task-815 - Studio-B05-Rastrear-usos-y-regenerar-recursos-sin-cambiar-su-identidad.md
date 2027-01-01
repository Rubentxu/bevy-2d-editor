---
id: TASK-815
title: Studio B05 | Rastrear usos y regenerar recursos sin cambiar su identidad
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:18:44Z'
updated_date: '2027-01-01T01:46:59Z'
labels:
  - studio-nativo
  - studio-b05
dependencies:
  - TASK-813
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-application/src/reimport.rs
  - crates/editor-application/src/changeset_service.rs
  - docs/studio-consolidacion/paridad/B05.md
priority: high
ordinal: 815000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en assets. Reutilizar importación y ChangeSet. Distinguir fuente, ajustes, derivados, ID persistente y Handle temporal. Exponer estas operaciones a Escena y Arte sin abrir otro editor.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y inventario de usos, hashes y eventos de carga. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Renombrar, trasladar y reimportar un PNG usado por dos escenas conserva ID y referencias al reabrir. AssetServer actualiza solo derivados invalidados.
- [ ] #2 Antes de borrar se enumeran usos y roturas. Cancelar no cambia el disco. Deshacer una reimportación restaura fuente gestionada, ajustes y derivados coherentes.
- [ ] #3 Control negativo. Un archivo ilegible o una revisión concurrente impide publicar resultados parciales. Se conserva la última versión válida y aparece el recurso afectado.
- [ ] #4 Reempaquetar dos dibujos después de insertar una celda al principio. Conservar enlaces por identidad o detener la operación indicando las dos correspondencias ambiguas. Invalidar solo derivados afectados.
- [ ] #5 Verificar en la revisión candidata las filas activas de B05 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar inventario de usos, hashes y eventos de carga y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Claim 815: implementador mcode-goal en worktree /var/tmp/mcode-815 rama mcode/task-815 base origin/main 34ef0c9 (B01+B02+B03). Reserva B05: reimport/changeset derivados, rastreo usos, regeneracion sin cambio identidad; no tocar loader/game_plan B04 salvo consumo. Builds bld CARGO_TARGET_DIR si, TMPDIR=/var/tmp/mcode-815-tmpdir.
<!-- SECTION:NOTES:END -->
