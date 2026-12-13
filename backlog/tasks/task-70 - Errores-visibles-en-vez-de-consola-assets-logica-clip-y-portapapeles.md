---
id: TASK-70
title: 'Errores visibles en vez de consola: assets, logica, clip y portapapeles'
status: In Progress
assignee: []
created_date: '2026-12-13T08:02:40Z'
updated_date: '2026-12-13T11:08:22Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 70000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Silencios verificados en inventario: catch solo console.error en rename/duplicate/delete/place asset (ProjectAssetBrowser.tsx:176,194,215,390), conectar/anadir nodo (LogicGraphEditor.tsx:120,146), Play/Stop local de clip sin comprobar resultado (AnimationClipSection.tsx:271,279), copiar codigo exportado sin catch ni confirmacion (ExportRustModal.tsx:42).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Las operaciones de assets y de grafos fallidas muestran un aviso visible (toast o role=status/alert) con el motivo
- [ ] #2 Play/Stop de clip confirma el estado resultante en la propia seccion (como crear/asignar ya hacen con clip-status)
- [ ] #3 Copiar la exportacion confirma el copiado o muestra el error si el portapapeles falla
<!-- AC:END -->
