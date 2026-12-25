---
id: TASK-70
title: 'Errores visibles en vez de consola: assets, logica, clip y portapapeles'
status: Done
assignee: []
created_date: '2026-12-13T08:02:40Z'
updated_date: '2026-12-25T09:19:12Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 70000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Silencios verificados en inventario: catch solo console.error en rename/duplicate/delete/place asset (ProjectAssetBrowser.tsx:176,194,215,390), conectar/anadir nodo (LogicGraphEditor.tsx:120,146), Play/Stop local de clip sin comprobar resultado (AnimationClipSection.tsx:271,279), copiar codigo exportado sin catch ni confirmacion (ExportRustModal.tsx:42).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Las operaciones de assets y de grafos fallidas muestran un aviso visible (toast o role=status/alert) con el motivo
- [x] #2 Play/Stop de clip confirma el estado resultante en la propia seccion (como crear/asignar ya hacen con clip-status)
- [x] #3 Copiar la exportacion confirma el copiado o muestra el error si el portapapeles falla
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-70)**: sin cambio de semantica, solo feedback visible. Assets: los catch de rename/duplicate/delete/place emiten toast de error con motivo en la cola compartida. Grafo: sin cambios, TASK-67 ya enrutaba connect/add/field al banner role=alert (las lineas de referencia del encargo estaban obsoletas). Clip: Play/Stop confirman estado resultante en clip-status sondeando get_animation_state. Copiar: confirmacion/error visible en export-rs-copy-status (solo el handler; el modal es TASK-71).
- **Evidencia**: spec task70 4/4 verde por UI (fallos reales de rename/place/delete con motivo, banner de grafo por self-connect, Play/Stop con fallo simulado y exito, copiar con exito y con portapapeles denegado); tsc/eslint/prettier limpios. CI 13/13 en PR #268.
- **Residuales**: el fallo de duplicate no es provocable por UI real (verificado con bridge stubbeado, documentado en el spec; cableado identico al probado con fallos reales); el de add-node tampoco (paleta de tipos validos, catch ya visible desde TASK-67). Hallazgo: export_code devuelve un Map sin .source y el textarea del modal esta siempre vacio, registrado como TASK-76.
- **Merge**: PR #268 squash (`3876a00`) en `origin/main`.
