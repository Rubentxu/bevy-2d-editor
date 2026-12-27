---
id: TASK-532
title: Evaluar gestores nativos según demanda real
status: Done
assignee: []
created_date: '2026-12-26T20:36:51Z'
updated_date: '2026-12-27T08:24:34Z'
labels:
  - r14
  - distribucion
  - draft
dependencies: []
priority: low
ordinal: 532000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-13] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-13). **Acción:** draft · **Prioridad:** low · **Oleada:** 4 No mantener cinco paquetes en paralelo. Cuando haya usuarios que pidan actualización mediante gestor, probar una receta Homebrew/WinGet o DEB/RPM/Flatpak; apuntar a los mismos bytes firmados, no recompilar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 [ ] Decidir por plataforma y demanda; PoC de install/update/uninstall y ownership gestor, publicar solo con autorización.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Encaje estudiado (supervision): draft no comprometido. No hay demanda acreditada en el repo (sin issues/usuarios de gestores/OCI/escritorio/crates/nightly); se conserva como evaluacion condicionada a demanda real. No ejecutar sin esa demanda.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit 7e997a1, evaluacion en §15. Demanda de gestores: ninguna en GitHub (6 issues totales, busqueda vacia) ni en el repo. Recomendacion: no adoptar todavia; desbloqueo observable definido (peticiones o mantenedor, release fijable por digest, artefacto smokeado). DEB encajaria con la baseline de TASK-521; Homebrew/WinGet bloqueados por TASK-531.
<!-- SECTION:FINAL_SUMMARY:END -->
