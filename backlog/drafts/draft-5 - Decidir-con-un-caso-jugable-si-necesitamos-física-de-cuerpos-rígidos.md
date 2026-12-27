---
id: DRAFT-5
title: Decidir con un caso jugable si necesitamos física de cuerpos rígidos
status: Draft
assignee: []
created_date: '2026-12-27T20:19:54Z'
labels: []
dependencies: []
priority: low
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
OPT-02 · Comparar la solución cinemática con Rapier o Avian solo si hay una necesidad de rotación, articulación o empuje.
laboratorio de perfiles físicos
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Fuente: Bevy-2D-R22-Rust.zip (OPT-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Probar cajas, péndulo y personaje. Registrar tamaño WASM, coste por paso y repetibilidad.
- [ ] #2 Un backend por mundo en la primera versión. Rechazar interacción imposible entre mundos. No introducir dependencia en juegos existentes sin beneficio medido.
<!-- AC:END -->
