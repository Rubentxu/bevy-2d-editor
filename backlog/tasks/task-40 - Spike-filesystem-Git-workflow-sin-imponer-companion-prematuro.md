---
id: TASK-40
title: Spike filesystem/Git workflow sin imponer companion prematuro
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:56Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-8
dependencies: []
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H8.04
type: task
ordinal: 40000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Elegimos la solución mínima para editar y versionar proyectos desde filesystem.

## Evidencia real requerida
UAT exportar/importar un proyecto y comparar hashes/semántica en Git local.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- docs/roadmaps/MASTER_ROADMAP.md#v1.0

Clave de migración: H8.04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Probar File System Access API; export/import zip y adapter nativo/companion con repositorio Git real. *(Verificado: correccion a la premisa — hoy no existe export/import zip de proyecto (sin dep zip ni pickers); UAT scriptada 12/12 PASS sobre el equivalente ProjectStore: snapshot OPFS->directorio/zip->Git->reimport SHA-256 identicos 10/10 incl. binario, zip determinista, repo temporal C1/C2, zip-slip 8/8. NOT_RUN: picker FSA en vivo y zip en el editor real.)*
- [x] #2 Identificar limitaciones por navegador; permisos; formato y recuperación. *(Verificado: pickers FSA solo Chromium (Chrome/Edge 86+, Opera 72+, Android 132+; Firefox negativo, Safari oposicion — documental MDN/WPDX); hallazgo de formato: solo 2/9 JSON byte-identicos a pretty-print, hace falta formateador canonico; tmp+rename y barrido .tmp OK.)*
- [x] #3 Decisión ADOPT/ADAPT/DEFER en Backlog; no bloquear workflow local OPFS si se aplaza. *(Verificado: decision ADAPT en docs/spikes/task40-filesystem-git.md — ADOPT zip determinista ya, ADAPT FSA tras feature-detection, DEFER companion; OPFS sigue por defecto y nada lo sustituye.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-40)**: ADAPT. Adoptar export/import zip determinista sobre ProjectStore (OPFS por defecto), adaptar FSA solo donde exista showDirectoryPicker, aplazar companion nativo (ADR-0033 ya preve FileSystemProjectStore).
- **Evidencia**: docs/spikes/task40-filesystem-git.md (215 lineas); UAT /tmp/task40-poc/uat_filesystem_git.py 12/12 PASS; repo temporal /tmp/task40-git-repo C1 `198ef29c`, C2 `b4058692`, re-export cero churn. NOT_RUN: picker FSA en vivo (sin navegador en la maquina; PoC /tmp/task40-poc/fsa-poc.html), zip en editor real (feature inexistente).
- **Residuales**: slice recomendado sin implementar (zip -> formateador canonico -> adaptador FSA); formato JSON no canonico (2/9) antes de prometer diffs limpios.
- **Merge**: PR #240 squash `b7dfb1d` en `origin/main`; CI 12/12 pass.
