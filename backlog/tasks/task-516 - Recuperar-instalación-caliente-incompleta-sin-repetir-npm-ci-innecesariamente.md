---
id: TASK-516
title: Recuperar instalación caliente incompleta sin repetir npm ci innecesariamente
status: In Progress
assignee: []
created_date: '2026-12-26T18:07:09Z'
updated_date: '2026-12-26T19:36:46Z'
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
- [ ] #1 Cold y hot sano mantienen instalación idempotente; marker válido con binario requerido ausente se repara una vez desde lock y explica motivo.
- [ ] #2 Si persiste ausencia o instalación falla, diagnóstico explícito y no guardar evidencia válida; ninguna descarga no bloqueada.
- [ ] #3 Fixture de ejecutable npm simulado prueba orden y recuento, sin red; medir coste caliente y conservar discovery local.
<!-- AC:END -->
