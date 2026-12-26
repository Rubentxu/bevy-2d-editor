---
id: TASK-522
title: Hacer el bundle web autónomo y abrir demos reales sin checkout
status: In Progress
assignee: []
created_date: '2026-12-26T20:35:25Z'
updated_date: '2026-12-26T22:18:10Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: high
ordinal: 522000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-03] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-03). **Acción:** create · **Prioridad:** high · **Oleada:** 1 El build de producción solo empaqueta dist; dev/preview sirven samples, gallery y kits mediante Vite. Producir un bundle estático completo con rutas y fuentes de inventario compartidas, sin duplicar catálogos ni copiar todo el repositorio.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 [ ] El artefacto web incluye solo muestras anunciadas, recursos, licencias y manifiestos/índice de galería necesarios; referencias existen, no hay recursos externos implícitos ni código fuente ajeno.
- [ ] #2 [ ] Servidor estático independiente sirve index/JS/WASM con MIME válido y rutas de recursos; un fichero inexistente no se interpreta como JSON por fallback SPA.
- [ ] #3 [ ] Desde un perfil fresco, Playwright sobre bytes del tar extraído (sin Vite dev ni mocks) comprueba editor listo, sample real cargado, galería utilizable e instancia/campo observables; guardar y rea
- [ ] #4 [ ] Respeta presupuesto WASM y mide tamaño total de bundle; desactiva/explica un catálogo que no pueda distribuirse en lugar de mostrar un control roto.
<!-- AC:END -->
