---
id: TASK-523
title: Permitir copia y restauración de un proyecto sin pérdida de borradores
status: In Progress
assignee: []
created_date: '2026-12-26T20:35:33Z'
updated_date: '2026-12-26T22:18:11Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: high
ordinal: 523000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-04] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-04). **Acción:** create · **Prioridad:** high · **Oleada:** 1 Implementar el residual adoptado por TASK-40: ZIP de proyecto sobre ProjectStore, no confundir Export Rust con backup. Proteger OPFS ante cambio de origen, reinstalación, import incompleto y muestra/tour sobre proyecto existente.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 [ ] Exportar proyecto completo (incluidos assets binarios), importar en perfil/origen nuevo y obtener equivalencia semántica y hashes de binarios; formato y versión declarados.
- [ ] #2 [ ] Validar conjunto completo antes de sustituir; import cancelado, inválido o sin espacio no altera escenas ni assets existentes; no escribir rutas fuera del proyecto; pedir confirmación explícita de
- [ ] #3 [ ] Abrir/cancelar Welcome Tour y cargar sample fallido con proyecto existente preserva sus datos e historial; demo se carga solo con destino/consentimiento claro.
- [ ] #4 [ ] Prueba de round-trip y fallos en store más una aceptación real sobre OPFS; UX informa cuota/persistencia y recomienda respaldo, sin asumir que navegador y CLI comparten filesystem.
<!-- AC:END -->
