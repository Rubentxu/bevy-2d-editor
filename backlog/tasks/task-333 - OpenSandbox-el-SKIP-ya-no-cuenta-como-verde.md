---
id: TASK-333
title: 'OpenSandbox: el SKIP ya no cuenta como verde'
status: Done
assignee: []
created_date: '2026-12-24T19:28:57Z'
updated_date: '2026-12-25T09:19:45Z'
labels:
  - audit-2026-12-r2
  - testing
  - security
  - area:security
  - clase:enhancement
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - docs/code-mode-opensandbox.md
priority: medium
type: enhancement
ordinal: 333000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El stage opensandbox-provider-tests de contracts (TASK-291) imprime SKIP y sale 0 cuando falta TASK189_TEST_OPENSANDBOX_URL. En la máquina de desarrollo la variable no existe, así que los 16 tests ignorados del contrato real del sandbox (code_mode 11 + generators 5) no corren en ningún gate y el stage figura verde. La única cobertura real fue manual (TASK-274 §3). El inventario los cuenta como cableados, no como ejecutados.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 Sin entorno de sandbox el resultado del gate es NOT_RUN visible en el resumen y en el recibo (nunca verde), sin bloquear el desarrollo local
- [x] #2 #2 Un carril (nocturno o manual) levanta el servidor OpenSandbox local y ejecuta los 16 tests; al menos una ejecución queda registrada en esta tarea
- [x] #3 #3 El inventario distingue «cableado» de «ejecutado en el último gate»
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Verificado por supervision: evidencia versionada docs/testing/opensandbox-provider-last-run.json (servidor local 1.3.1, 16 passed/0 failed, wall 36.4s) y logica notRun en contracts.pipeline.kts:256+. El carril scripts/opensandbox-provider-tests.sh levanta el servidor y ejecuta ambas suites --ignored en una orden
<!-- SECTION:FINAL_SUMMARY:END -->
