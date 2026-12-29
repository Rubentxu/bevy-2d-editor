---
id: TASK-328
title: Corregir las 21 vulnerabilidades de dependencias y auditarlas en el gate
status: Done
assignee: []
created_date: '2026-12-24T19:28:00Z'
updated_date: '2026-12-25T09:19:44Z'
labels:
  - audit-2026-12-r2
  - security
  - area:security
  - clase:task
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - deny.toml
priority: high
type: task
ordinal: 328000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
cargo audit sobre el Cargo.lock de HEAD (658 crates): 21 vulnerabilidades y 17 avisos. Afectan a dependencias directas rmcp 1.8 (RUSTSEC-2026-0462, usado por editor-mcp-server y el SDK) y tokio 1.52.3 (RUSTSEC-2026-0486); además rustls (4), serde_json (3), quinn-proto, quick-xml, url, heapless, ttf-parser. Alcance real en los binarios publicados: no mapeado. npm audit en frontend/: 12 avisos (2 críticos: vite <=6.4.5 y cross-spawn; el resto high y moderate), todos por devDependencies — vite construye el bundle que se publica. Hay 5 PRs de dependabot abiertos (#194 a #198; uno sube vite 6 a 8). Ningún stage de pipelines/ audita dependencias.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 cargo audit sale 0 sobre el Cargo.lock de HEAD, o solo con avisos exceptuados y justificados en deny.toml
- [x] #2 #2 npm audit sin vulnerabilidades críticas ni altas en frontend/ (prod y dev), con los PRs de dependabot resueltos
- [x] #3 #3 Un stage del gate completo ejecuta cargo audit y npm audit y falla ante vulnerabilidades no exceptuadas
- [ ] #4 #4 La suite Rust completa y la cohorte smoke siguen en verde tras las actualizaciones (recibo registrado)
<!-- AC:END -->
