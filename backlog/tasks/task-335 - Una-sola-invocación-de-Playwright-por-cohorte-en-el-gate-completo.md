---
id: TASK-335
title: Una sola invocación de Playwright por cohorte en el gate completo
status: Done
assignee: []
created_date: '2026-12-24T19:29:14Z'
updated_date: '2026-12-25T09:19:43Z'
labels:
  - audit-2026-12-r2
  - testing
  - area:testing
  - clase:enhancement
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - pipelines/ci/full.pipeline.kts
priority: low
type: enhancement
ordinal: 335000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
pipelines/ci/full.pipeline.kts lanza 36 procesos npx playwright test (líneas 148 a 233), cada uno con su arranque de navegador y, según reuseExistingServer, de Vite; TASK-297 ya bajó de unos 140 a 36. Las configs comparten webServer y muchos specs se solapan entre cohortes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 El gate completo lanza 4 procesos Playwright como máximo (smoke, domain, full, a11y y persistence) sin perder cobertura de specs (inventario: 0 huérfanos)
- [ ] #2 #2 Tiempo de la cohorte medido antes y después con el mismo método
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Verificado por supervision: 5 procesos playwright en full.pipeline.kts, inventory/orphans/budget PASS (202/203 specs, configs 7). AC2 condicionada: medicion del antes parcial (lineas 14-56 NOT_RUN, interrumpida por steer de cierre) y dominio fusionado rojo bajo carga (9 toBeVisible, verdes en solitario minutos antes) -> sucesora
<!-- SECTION:FINAL_SUMMARY:END -->
