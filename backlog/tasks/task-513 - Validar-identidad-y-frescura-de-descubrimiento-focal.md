---
id: TASK-513
title: Validar identidad y frescura de descubrimiento focal
status: Done
assignee: []
created_date: '2026-12-26T18:06:43Z'
updated_date: '2026-12-26T18:20:52Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:testing
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 513000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
selection.mjs:365–376 caché de módulo, identidad basename en selector y parser tolerante. Sondas reproducen aceptación de resultado caducado y comando para homónimo raíz. Reusar --list por config dentro de una planificación, ruta relativa canónica y validar forma reporte. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-J y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Segunda planificación con cambios/listado diferente no hereda cobertura de la primera; una consulta por config dentro de cada plan.
- [x] #2 Dos specs homónimas en directorios distintos nunca se confunden; declarar/no-discover y filtro CLI respetan ruta canónica exacta.
- [x] #3 Reporte ajeno/malformado se clasifica list-error, no como reporte vacío válido; Quick sin nuevos subprocess, medir selector y --list real (AC4 de TASK-501 pendiente).
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: 5 tests TASK-513 en verde sobre 6b84cf9. Tres defectos reproducidos: la cache entre planes heredaba cobertura del primero, la identidad por basename acreditaba un homonimo a otro spec y un informe ajeno parseaba como vacio valido. Ahora re-listado por plan, identidad por ruta canonica + sha256 con frescura explicita y esquema minimo de informe. Medida cold/warm focal real incluida; metadataCache de cargo residual anotado fuera de alcance.
<!-- SECTION:FINAL_SUMMARY:END -->
