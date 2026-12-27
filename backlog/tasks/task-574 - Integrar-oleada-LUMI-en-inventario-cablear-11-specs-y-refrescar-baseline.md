---
id: TASK-574
title: 'Integrar oleada LUMI en inventario: cablear 11 specs y refrescar baseline'
status: Done
assignee: []
created_date: '2026-12-27T12:15:13Z'
updated_date: '2026-12-27T12:43:36Z'
labels:
  - agent-first
  - r15
  - testing
dependencies: []
priority: high
ordinal: 574000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
No ejecutes el FULL: integra los artefactos de verificacion de la oleada R15 LUMI + mejoras derivadas (TASK-555..573) en el inventario/pipeline oficial. Medido tras cerrarlas: 11 specs huerfanas (task556-lumi-import, task557-lumi-gui, task559-lumi-cross, task561-lumi-hybrid-e014, task562-discovery-measure, task565-lumi-restore, task567-lumi-animation, task568-lumi-camera-hud, task570-discovery, task571-play-match-surface, task573-create-activates). Cablear cada spec a su config+pipeline con el patron vigente (declarations en cohortes, referencias, pines si la politica los exige; configs focales como launchers en puertos propios), registrar tambien la herramienta capability-coverage de TASK-563 y los tests Rust nuevos si el inventario los exige, refrescar baseline solo con conteos medidos, y re-aislar sin debilitar asserts cualquier regresion que el cableado destape (ojo: la cola de task557 tiene GAP-PINs declarados que pueden fallar al ejecutarse cableada; si ocurre, aislar con evidencia y no declarar verde). Objetivo: inventory/orphans/budget en verde con 0 huerfanas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 inventory.mjs/orphans.mjs/budget.mjs en verde: 0 specs huerfanas de la oleada LUMI
- [x] #2 Cada spec cableada ejecuta en su gate declarado segun politica sin debilitar asserts (GAP-PINs de 557 aislados con evidencia si fallan)
- [x] #3 Baseline refrescado solo con conteos medidos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico el trio en HEAD: inventory PASS, orphans 0, budget PASS sobre e6be7c8. Las 11 specs LUMI quedan cableadas en sus cohortes/pasos titulares con baseline refrescado por conteo medido. Los GAP-PIN de TASK-557 quedan aislados con evidencia en el informe del worker, sin asserts debilitados ni verde fingido.
<!-- SECTION:FINAL_SUMMARY:END -->
