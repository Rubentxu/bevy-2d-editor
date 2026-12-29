---
id: TASK-301
title: Clave de OpenSandbox por env (no argv) y URL de provider loopback en Code Mode
status: Done
assignee: []
created_date: '2026-12-24T15:46:51Z'
updated_date: '2026-12-25T09:19:38Z'
labels:
  - audit-2026-12
  - security
  - area:security
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: medium
type: task
ordinal: 301000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos Media de seguridad en Code Mode: la API key de OpenSandbox viaja por argv (--opensandbox-api-key=…, extension/generator/sandbox.rs:443), visible en /proc para el mismo usuario, y el Cli deriva Debug con ese campo (bin/editor-code-mode.rs:240); la URL del provider solo exige http:// (editor-code-mode.rs:345) — contraste: ai-proxy config.rs:386 sí exige loopback. Pasar la clave por env del hijo (el harness ya lee EDITOR_CODEMODE_OPENSANDBOX_API_KEY), redactar el Debug del Cli y exigir host loopback para el provider salvo opt-in explícito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La clave no aparece en argv ni en /proc del hijo, y el Debug del CLI la redacta
- [x] #2 Una URL de provider http no-loopback es rechazada sin opt-in explícito; los tests focales de code-mode pasan
<!-- AC:END -->
