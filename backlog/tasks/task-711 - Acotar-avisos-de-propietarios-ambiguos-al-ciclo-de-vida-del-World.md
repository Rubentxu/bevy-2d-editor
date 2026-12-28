---
id: TASK-711
title: Acotar avisos de propietarios ambiguos al ciclo de vida del World
status: Done
assignee: []
created_date: '2026-12-28T21:43:18Z'
updated_date: '2026-12-28T22:17:37Z'
labels:
  - r26
  - r26-b22
  - runtime
dependencies:
  - TASK-702
priority: medium
ordinal: 711000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b22 · P1 · fuentes: R26-05
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Thread-local por Entity bits puede suprimir diagnóstico de otro mundo y sobrevivir a rebuild.

Propietario funcional: runtime. Alcance candidato: crates/editor-bevy/src/actuator_bus.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-411, TASK-596.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/actuator_bus.rs#L26
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/actuator_bus.rs#L164

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests con 2 World/App y reinicio; prueba de poda.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resource del World usa identidad contextual y poda al despawn/rebuild.
- [x] #2 Dos Apps con mismos bits emiten diagnósticos independientes; reinicio y crecimiento acotado.
- [x] #3 Preservar dedup dentro de un mismo intento, sin degradar telemetría existente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 65a64f5 (verificado por supervisor: actuator_bus.rs + 3 líneas en preview_runtime.rs). Dedup de diagnósticos de propietario ambiguo ahora Resource del World con clave Entity contextual y poda por corrida de actores despawneados/reconstruidos; dos mundos independientes; crecimiento acotado a actores vivos. Evidencia en worktree aislado (árbol principal roto por WIP ajeno): actuator_bus 13 passed; integración del área 14 passed. Clippy bloqueado por error preexistente en editor-model (0 avisos en sus ficheros). Límite: predicado de vida = conserva PlayerController.
<!-- SECTION:FINAL_SUMMARY:END -->
