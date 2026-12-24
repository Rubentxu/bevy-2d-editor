---
id: TASK-300
title: >-
  Higiene de secretos en ai-proxy: Debug redactado, https salvo loopback y
  fallback getrandom
status: In Progress
assignee: []
created_date: '2026-12-24T15:46:43Z'
updated_date: '2026-12-24T16:17:48Z'
labels:
  - audit-2026-12
  - security
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: medium
ordinal: 300000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos de la auditoría de seguridad en crates/ai-proxy: (Media) AppConfig deriva Debug con la API key en campo público (src/config.rs:81) — mismo patrón que TASK-261 corrigió en SandboxConfig; (Baja) OPENAI_BASE_URL admite http:// con clave en claro hacia base no-loopback (config.rs:240); (Baja) fallback de token de sesión xorshift predecible si falla /dev/urandom (session.rs:109). Debug manual con <redacted> como sandbox.rs:250; exigir https salvo loopback; usar getrandom también en el fallback (el crate ya está en el árbol vía dependencias).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ningún Debug/Display de ai-proxy imprime la API key (test o revisión con grep de los puntos de log)
- [ ] #2 OPENAI_BASE_URL no-loopback exige https y el fallback de token usa getrandom
<!-- AC:END -->
