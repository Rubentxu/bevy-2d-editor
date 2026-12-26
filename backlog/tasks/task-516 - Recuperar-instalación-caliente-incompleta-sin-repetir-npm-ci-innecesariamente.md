---
id: TASK-516
title: Recuperar instalación caliente incompleta sin repetir npm ci innecesariamente
status: Done
assignee: []
created_date: '2026-12-26T18:07:09Z'
updated_date: '2026-12-26T19:43:08Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:testing
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: medium
type: task
ordinal: 516000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
tools/npm-ci-if-stale.sh:5–10 confía solo en hash de manifests. Fixture con key coincidente y binario ausente devuelve exit 0; el lister sí falla, pero el operador no recupera con helper. Añadir postcondición opcional y reparación acotada con lock. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-M y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cold y hot sano mantienen instalación idempotente; marker válido con binario requerido ausente se repara una vez desde lock y explica motivo.
- [x] #2 Si persiste ausencia o instalación falla, diagnóstico explícito y no guardar evidencia válida; ninguna descarga no bloqueada.
- [x] #3 Fixture de ejecutable npm simulado prueba orden y recuento, sin red; medir coste caliente y conservar discovery local.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: 9 tests TASK-516/500 en verde sobre 0659c1d con conteo exacto de llamadas npm. Una instalacion a medias con clave valida pasaba siempre; ahora la clave exige completitud comprobable (hidden lock coherente, paquetes y .bin de playwright/vite), repara solo el enlace si eso falta (0 npm ci) y solo reinstala ante incompletitud real, sin dejar clave valida si la reparacion falla. npm ci real en frio no ejecutado (simulado): declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
