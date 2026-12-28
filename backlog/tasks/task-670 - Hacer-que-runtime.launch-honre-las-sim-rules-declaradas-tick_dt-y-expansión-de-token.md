---
id: TASK-670
title: >-
  Hacer que runtime.launch honre las sim-rules declaradas (tick_dt y expansión
  de token)
status: To Do
assignee: []
created_date: '2026-12-28T11:36:38Z'
labels:
  - sucesora-r24
  - runtime
dependencies: []
priority: high
ordinal: 670000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-668 (R24-15b). El contraste agéntico por lotes de las tres rutas (MCP, WebMCP sidecar, Code Mode) diverge del patrón de TASK-667 en score@tick_token 14 (patrón 2/4, ruta 1/4; final playing 3/4 sin victoria acreditada). Causa raíz registrada en target/comparar-agentico-668.json: la escena declara sim-rules-v2-60hz (1/60 s) pero runtime.launch no acepta tick_dt y el host corre siempre a 0,1 s (snapshot tick_dt_secs=0.10000000149011612); expandir a 6 pasos/token empeora (lose_enemy). Antecedentes TASK-668, TASK-667, TASK-628. Base d4decb5+ · crates/editor-bevy/src/runtime_service.rs (runtime.launch).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 runtime.launch acepta y honra el tick_dt declarado por las sim-rules de la escena (verificable en el snapshot de la sesión), sin romper el default histórico de los proyectos sin reglas declaradas.
- [ ] #2 El contraste de scripts/comparar-nivel3-agentico.mjs acredita la misma traza que TASK-667 en nivel-3 por las rutas agénticas compatibles, o nombra la primera divergencia restante sin victoria heredada.
<!-- AC:END -->
