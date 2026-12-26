---
id: TASK-456
title: Un Scene Asset nace vacio y la UI no ofrece anadirle entidades
status: Done
assignee: []
created_date: '2026-12-26T00:56:49Z'
updated_date: '2026-12-26T03:11:56Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: medium
type: bug
ordinal: 456000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-25): crear un Scene Asset desde el navegador lo deja sin entidades y el asset-authoring-host no ofrece add-entity ni picker para poblarlo; la unica via de contenido hoy es importar .bsn externo. Sin autoria en UI, el flujo de prefabs propios queda cojo (el curso lo rodea importando bsn). Ofrecer en asset-authoring-host el mismo flujo de entidades que la escena (add entity, componentes). Registro E-015.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear un Scene Asset y abrirlo en autoria muestra add-entity funcional
- [x] #2 Un prefab propio creado en UI se coloca como instancia con override y revert
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 61163f7 (worker: spec AC1+AC2 verde — crear asset, add-entity, colocar instancia, override y revert reales; regresion task79 verde; write-back Rust 11 passed). El host no tenia prop de entidades (texto vacio sin boton): CTA compartido reutilizando el flujo de escena. Hallazgo mayor: write_back_focus llamaba Instant::now() en wasm32 y paniqueaba TODA dispatch de escena en el navegador (place_scene_instance incluido), junto a los unreachable de undo observados en 465/467 — fix minimo con deadline perezoso. Rename inline y gap de defaults builtin en lane de assets quedan declarados fuera de AC.
<!-- SECTION:FINAL_SUMMARY:END -->
