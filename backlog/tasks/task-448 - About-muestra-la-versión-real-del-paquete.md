---
id: TASK-448
title: About muestra la versión real del paquete
status: Done
assignee: []
created_date: '2026-12-25T23:16:55Z'
updated_date: '2026-12-25T23:21:28Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:frontend-shell
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: low
type: task
ordinal: 448000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residual E-004 de TASK-446: el dialogo About hardcodea Bevy 2D Editor v0.80.0 en AppShell.tsx mientras frontend/package.json declara 0.110.13 (verificado al integrar). Importar la version real del paquete (fuente unica) en el dialogo About, sin tocar otra cosa. Prueba focal minima: el texto visible coincide con package.json. Reserva: frontend-shell. Antecedentes: TASK-446 (E-004 oportunista registrado, no forzado por no compartir ambito).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 About muestra la version de package.json (sin hardcodeo)
- [x] #2 Prueba focal verifica el texto visible
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: import de package.json en AppShell y version 0.110.13 coinciden sobre bc20edf (worker: spec focal 1 passed con control RED revertido que recibia v0.80.0, tsc 0). Sin constante previa en el proyecto: package.json es la fuente unica. Build de produccion no ejecutado: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
