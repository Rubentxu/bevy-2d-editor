---
id: TASK-327
title: Publicar v0.110.13 desde main verificado y avisar en v0.110.12
status: Done
assignee: []
created_date: '2026-12-24T19:27:41Z'
updated_date: '2026-12-25T09:19:44Z'
labels:
  - audit-2026-12-r2
  - distribution
  - security
  - area:security
  - clase:task
  - oleada:audit-r2
milestone: m-12
dependencies:
  - TASK-325
references:
  - docs/distribution-plan.md
priority: high
type: task
ordinal: 327000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La release publicada v0.110.12 (no prerelease, 2026-12-24T15:53Z) está etiquetada en 0dd29f1, un commit ANTERIOR a toda la remediación de la auditoría de seguridad: 82 commits de main quedaron fuera. Verificado en el commit del tag: filesystem.rs no llama a canonicalize (escape por symlink, TASK-299), la clave de OpenSandbox viaja en argv (sandbox.rs:444, TASK-301), AppConfig deriva Debug con la API key (crates/ai-proxy/src/config.rs:81, TASK-300) y el gate --read-only del MCP es fail-open (TASK-302). El README («Download — no build») envía a los usuarios a esos binarios nativos, que incluyen editor-mcp-server, editor-sdk-server y editor-code-mode. SHA256SUMS y SBOM sí cuadran con los assets publicados.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 Etiqueta y release creadas desde un commit con cargo test --workspace --all-targets en verde y recibo del gate completo registrado en esta tarea
- [x] #2 #2 Smoke por plataforma desde los bytes del candidato registrado; macOS y Windows siguen declarados NOT_RUN o pasan a probados
- [x] #3 #3 La release v0.110.12 muestra una nota visible: sus binarios nativos contienen defectos de seguridad corregidos en v0.110.13
- [x] #4 #4 CHANGELOG de v0.110.13 lista los fixes de seguridad incluidos (TASK-299 a TASK-305) y el README apunta a la nueva versión
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
v0.110.13 publicada desde c1ed3a3 (== origin/main): assets native+web+SHA256SUMS+SBOM verificados por supervision (gh release view + sha256sum -c OK); nota de seguridad visible al frente de v0.110.12; macOS/Windows NOT_RUN declarados
<!-- SECTION:FINAL_SUMMARY:END -->
