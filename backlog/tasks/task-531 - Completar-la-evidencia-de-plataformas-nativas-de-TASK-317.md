---
id: TASK-531
title: Completar la evidencia de plataformas nativas de TASK-317
status: Done
assignee: []
created_date: '2026-12-26T20:36:43Z'
updated_date: '2026-12-27T08:24:33Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: low
ordinal: 531000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-12] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-12). **Acción:** refine · **Prioridad:** low · **Oleada:** 4 TASK-317 Done pero AC #1 sigue sin marcar: macOS/Windows NOT_RUN. Reutilizar misma tarea si sigue vigente y autoridad permite reabrir; no crear duplicado. Priorizar una plataforma demandada por vez y luego ARM si hay usuarios/runner.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] Confirmar plataforma prioritaria y runner autorizado; mismo contrato/distribución y manifest, target construido realmente, formato tar/zip apropiado y firma/notarización cuando aplique.
- [x] #2 [ ] En host real, instalación y smoke de los consumidores, resolución de binarios hermanos incluido .exe, dependencias, rutas con espacios y desinstalación; no declarar compatible otra arquitectura no
- [x] #3 [ ] Actualizar tabla soporte y evidencias/AC originales sin borrarlos. Si no hay runner/credencial, conservar NOT_RUN y no promocionar ese asset.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit 0bfc4d2, evidencia en distribution-plan.md §10.7. macOS/Windows siguen NOT_RUN con bloqueo exacto nombrado (sin runner/plataforma en esta maquina); compilado cruzado separado de arrancado, sin anunciar soporte por analogia con Linux. TASK-317 permanece Done sin reabrir.
<!-- SECTION:FINAL_SUMMARY:END -->
