---
id: TASK-609
title: Hacer fiable y barata la enumeración de pruebas de navegador
status: To Do
assignee: []
created_date: '2026-12-27T20:15:11Z'
labels: []
dependencies: []
priority: high
ordinal: 609000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-12 · La declaración estática no garantiza que Node 24 pueda importar las pruebas. Evitar enumerar tres veces el mismo proyecto.
sampleLoader.ts, Playwright y pipeline-inventory
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-592
R17 · discovery.patch, logs/inventory-cargo.log e inventory-patched.log. Separar ausencia de Cargo y fallo de importación JSON.
Fuente: Bevy-2D-R22-Rust.zip (L17-12), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con Cargo disponible y Node 24, --list incluye task484 y las 92 pruebas de inventario pasan. Mantener el empaquetado web.
- [ ] #2 Agrupar consultas por configuración y proyecto en un mismo proceso. Si cambia un spec, una dependencia, el lockfile o la configuración, invalidar el resultado.
- [ ] #3 Comparar listas por identificador y número de invocaciones con la ruta anterior. Una enumeración fallida se informa como tal. No omitir tests sin causa.
<!-- AC:END -->
