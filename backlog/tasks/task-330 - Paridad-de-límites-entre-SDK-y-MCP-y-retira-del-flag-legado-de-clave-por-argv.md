---
id: TASK-330
title: Paridad de límites entre SDK y MCP y retira del flag legado de clave por argv
status: Done
assignee: []
created_date: '2026-12-24T19:28:27Z'
updated_date: '2026-12-25T09:19:45Z'
labels:
  - audit-2026-12-r2
  - security
  - area:security
  - clase:bug
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - crates/editor-model/src/limits.rs
priority: medium
type: bug
ordinal: 330000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El servidor MCP limita el documento a 1 MiB (editor-mcp-server.rs:127,1190) y el replay a 8 MiB (:129,1129). El servidor SDK, que expone las mismas operaciones, no pone tope: arg_string clona cualquier string (crates/editor-bevy/src/bin/editor-sdk-server.rs:135-142), playtest_document parsea cualquier tamaño (:815-828) y el bucle reader.lines() no tiene techo (:949-968). Además el flag legado --opensandbox-api-key de editor-code-mode sigue aceptado (:337,349) aunque TASK-301 pasó la clave por entorno; en argv es visible para cualquier proceso del mismo usuario. Los límites canónicos ya existen en editor_model::limits.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 Las tres entradas del SDK aplican editor_model::MAX_DOCUMENT_BYTES y el tope de replay, con el mismo código de error que el MCP
- [x] #2 #2 --opensandbox-api-key se retira o el binario falla remitiendo a EDITOR_CODEMODE_OPENSANDBOX_API_KEY; ningún test ni script lo usa
- [x] #3 #3 Tests de límite en ambos servidores con el mismo fixture (paridad verificada)
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Topes SDK con mismo codigo invalid_input que MCP (verificado por supervision: tests playtest en ambos servidores 3+3 passed tras reconstruir bins; el primer rerun uso un bin stale del target compartido)
<!-- SECTION:FINAL_SUMMARY:END -->
