---
id: TASK-777
title: Revisar traducciones y variables del HUD en contexto
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:00Z'
updated_date: '2026-12-30T09:53:11Z'
labels:
  - estudios-2d
  - localización
  - agent-first
dependencies:
  - TASK-758
references:
  - crates/editor-application/src/localization_service.rs
  - crates/editor-semantic-cohort/tests/localization_service.rs
priority: medium
ordinal: 777000
workflow_history:
  - at: '2026-12-29T10:46:00Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El servicio permite lotes y detectar variables. Revisar texto sin su contexto provoca roturas en pantalla.

Reutilizar TASK-227. Punto de entrada en crates/editor-application/src/localization_service.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ventana dedicada con árbol de claves, idiomas en paralelo, búsqueda y vista pseudo localizada del HUD. Volver conserva clave y pantalla. Distinguir estimación de medida real.
- [ ] #2 Repetir import_batch, resolve, placeholder_report y export_batch mediante un adaptador Rust público. Comparar valores, fallback y variables en dos idiomas.
- [ ] #3 Una variable perdida señala la clave. Una revisión obsoleta no sobrescribe la traducción. Reimportar sin cambios conserva el contenido.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T09:53:11Z

---

Claim mcode-777: reserved by mcode-goal on branch mcode/task-777 (worktree /var/tmp/mcode-777) from origin/main 39610a6. Implementing AC1-3: dedicated HUD localization window + public Rust adapter roundtrip.

---
<!-- COMMENTS:END -->
