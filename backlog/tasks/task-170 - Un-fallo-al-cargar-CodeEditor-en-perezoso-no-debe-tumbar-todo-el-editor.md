---
id: TASK-170
title: Un fallo al cargar CodeEditor en perezoso no debe tumbar todo el editor
status: Done
assignee: []
created_date: '2026-12-16T19:50:30Z'
updated_date: '2026-12-25T09:19:19Z'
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
ordinal: 170000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: diagnostico TASK gate sh-6 (2026-12-16). La carga perezosa de CodeEditor (React.lazy) contra un Vite con cache de deps invalidada (504 Outdated Optimize Dep) rechazaba y, sin ErrorBoundary en frontend/src, React desmontaba el arbol entero: pantalla vacia y tres tests de code-editor en rojo. Con servidor fresco los tests pasan sin cambios; el defecto de producto es la fragilidad: un chunk que falla tumba el shell completo. Endurecer: (1) ErrorBoundary con reintento envolviendo el Suspense de CodeEditor en useAppModeController, de modo que el fallo muestre un error recuperable y el resto del editor siga vivo; (2) optimizeDeps.include en vite.config.ts para las deps de CodeMirror (@uiw/react-codemirror, @codemirror/lang-rust, @uiw/codemirror-theme-vscode) para que la primera apertura no atraviese una ventana de reoptimizacion; (3) retirar el lazy(CodeEditor) muerto sin uso en App.tsx:44. No es un arreglo de tests: prohibido subir timeouts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Si el chunk de CodeEditor falla al cargar, el shell del editor permanece montado y se muestra un error con accion de reintento
- [x] #2 vite.config incluye en optimizeDeps las dependencias de CodeMirror del code editor
- [x] #3 No queda ningun lazy(CodeEditor) sin uso en App.tsx
- [x] #4 Spec code-editor (3 tests del gate) y test de contenedor de capabilities-smoke en verde en focal solo
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Integrado en main: 9de068c (ErrorBoundary reutilizable con reintento que recrea el lazy, optimizeDeps.include CodeMirror, lazy muerto fuera de App.tsx). Evidencia: build frontend exit 0 (chunk CodeEditor separado), code-editor 3 passed, capabilities-smoke contenedor 1 passed. Declarado: el clic de reintento con fallo de chunk inyectado no se ejercito en navegador; verificado por construccion, tipos y build.
<!-- SECTION:FINAL_SUMMARY:END -->
