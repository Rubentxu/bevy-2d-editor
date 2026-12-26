---
id: TASK-457
title: Textos de CTA inconsistentes entre estados vacio y con entidades
status: Done
assignee: []
created_date: '2026-12-26T00:56:59Z'
updated_date: '2026-12-26T02:50:54Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: low
type: bug
ordinal: 457000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-25): los CTAs de jerarquia/escena usan textos distintos segun el estado (vacio vs con entidades), lo que rompe la memoria muscular. Unificar catalogo de acciones y etiquetas (ver TASK-446 como base). Registro E-012.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El mismo CTA usa el mismo texto en todos los estados de la jerarquia
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 8be268a (worker: spec focal 2 passed, regresiones 11 passed; 1 fallo task88 AC2 preexistente reproducido en base limpia). Censo real: el texto visible ya era identico; divergian el title y la presencia de los CTA de logica segun estado — ahora un solo helper proyecta el catalogo TASK-446 en ambas ramas y los CTA de logica existen en vacio y poblado. Superficies distintas (Inspector, sin escena, por fila) documentadas sin unificar a ciegas.
<!-- SECTION:FINAL_SUMMARY:END -->
