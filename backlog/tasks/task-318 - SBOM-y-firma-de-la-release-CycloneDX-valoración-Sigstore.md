---
id: TASK-318
title: SBOM y firma de la release (CycloneDX + valoración Sigstore)
status: Done
assignee: []
created_date: '2026-12-24T15:49:48Z'
updated_date: '2026-12-25T09:19:32Z'
labels:
  - distribution
  - integrity
  - area:tooling
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-312
references:
  - docs/distribution-plan.md
priority: low
type: task
ordinal: 318000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
§7/§10.8 del plan: la release lleva SHA256SUMS + BUILD-INFO.txt, pero ni SBOM ni firma (no se simula nivel SLSA). Generar SBOM CycloneDX desde cargo metadata + dependencias npm asociado al mismo digest publicado, y valorar firma del SHA256SUMS (p. ej. Sigstore) con identidad del publicador. Accionable sin credenciales de registro; la firma exige decisión del operador sobre el firmante.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La release publica un SBOM CycloneDX cuyos componentes corresponden al árbol de dependencias del commit taggeado
- [x] #2 La firma existe con identidad verificable o queda rechazada con motivo registrado (no un hash disfrazado de firma)
<!-- AC:END -->
