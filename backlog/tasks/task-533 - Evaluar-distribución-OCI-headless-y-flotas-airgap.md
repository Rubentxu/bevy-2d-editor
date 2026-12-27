---
id: TASK-533
title: Evaluar distribución OCI headless y flotas/airgap
status: In Progress
assignee: []
created_date: '2026-12-26T20:37:00Z'
updated_date: '2026-12-27T08:24:35Z'
labels:
  - r14
  - distribucion
  - draft
dependencies: []
priority: low
ordinal: 533000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-14] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-14). **Acción:** draft · **Prioridad:** low · **Oleada:** 4 Si hay CI/equipos administrados, evaluar imagen OCI versionada/digest para CLI/MCP y bundle estático; instalación por usuario o gestor corporativo, mirror de assets firmados y manifest offline. No añadir Kubernetes ni SaaS por defecto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 [ ] Un caso real CI/empresa instala/pinea sin red externa, volumen explícito, no root, sin secretos embebidos; gestión de versiones reproducible con repos existentes.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Encaje estudiado (supervision): draft no comprometido. No hay demanda acreditada en el repo (sin issues/usuarios de gestores/OCI/escritorio/crates/nightly); se conserva como evaluacion condicionada a demanda real. No ejecutar sin esa demanda.
<!-- SECTION:NOTES:END -->
