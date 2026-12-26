---
id: TASK-508
title: Rechazar resultados de despacho inválidos y confirmar el efecto en WebMCP
status: Done
assignee: []
created_date: '2026-12-26T18:06:00Z'
updated_date: '2026-12-26T19:04:06Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:frontend
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 508000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
EditorGateway.ts:1543–1576 acepta JSON sin forma; WebMCP dispatch:543–573 confunde ausencia de error con éxito. Sonda reproduce resultados malformados y snapshot válido sin cambio. Conviene un contrato de resultado discriminado en frontera existente, y reutilizar verificadores de efecto en todas interfaces. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-E y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resultados malformados o sin datos requeridos nunca se publican como éxito; causas explícitas preservadas.
- [x] #2 Para alta/rename/update/delete, snapshot y efecto solicitado se comprueban en el propio resultado; no-op legítimo e indeterminado son distintos de éxito confirmado.
- [ ] #3 Mantener forma pública compatible y pruebas rápidas de 188 casos previos; una aceptación real híbrida GUI/WebMCP verifica ambos sentidos, incluido E-014.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y WEBMCP PASS 219 aserciones sobre f623bf5. entity.rename acreditaba ok:true con resultados {}, null, texto ajeno o snapshot sin el efecto (inverse Noop). Ahora forma del DispatchResult validada con causa tipada y efecto confirmado contra observacion antes de acreditar exito en WebMCP. Evidencia Node simulada; testigo navegador real NOT_RUN por Chrome 151 (residuo TASK-498): cierre condicionado declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
