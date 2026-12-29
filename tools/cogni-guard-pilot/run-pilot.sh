#!/bin/sh
# TASK-740: reproducción del piloto CogniCode/Guard (SOLO asesoría, nunca gate).
# Los exit codes de `scan` se conservan tal cual: 0 = sin observaciones,
# 1 = observaciones, 2 = error, 3 = incompleto. Nunca se usa `|| true`
# para disfrazar un fallo. Ejecutar desde la raíz del repo:
#   sh tools/cogni-guard-pilot/run-pilot.sh [dir-salida]
set -u
OUT=${1:-/tmp/pilot740-repro}
mkdir -p "$OUT"
cd "$(dirname "$0")/../.." || exit 1

echo "== identidad =="
cognicode --version 2>/dev/null | head -1
cognicode-guard --version 2>/dev/null | head -1
cognicode-guard capabilities 2>/dev/null | head -20

echo "== self-cert de packs (fixtures) =="
# demo.arch y self-host viven en el repo de Guard; si no están, se anota y sigue.
GUARD_REPO=${GUARD_REPO:-/var/mnt/DiscoAgentic/Proyectos/10-rust/cognicode-platform/cognicode-guard}
for pack in "$GUARD_REPO/examples/packs/demo.arch.json" "$GUARD_REPO/self-host/guard-architecture.json"; do
  if [ -f "$pack" ]; then
    cognicode-guard rules test --pack "$pack" > "$OUT/selfcert-$(basename "$pack").txt" 2>&1
    echo "$pack exit=$? -> $OUT/selfcert-$(basename "$pack").txt"
  else
    echo "NOT_RUN pack ausente: $pack"
  fi
done
cognicode-guard rules test --pack tools/cogni-guard-pilot/bevy-pilot.arch.json \
  > "$OUT/selfcert-bevy-pilot.arch.txt" 2>&1
echo "bevy-pilot.arch exit=$? (esperado 0, 10/10 fixtures)"
cognicode-guard rules test --pack tools/cogni-guard-pilot/bevy-pilot.metrics.json \
  > "$OUT/selfcert-bevy-pilot.metrics.txt" 2>&1
echo "bevy-pilot.metrics exit=$? (esperado 3: el harness no tiene backend MetricThreshold en 0.27.5)"

echo "== scans Guard arquitectura por raíz de crate =="
for spec in "app:crates/editor-application/src" "model:crates/editor-model/src" "bevy:crates/editor-bevy/src"; do
  name=${spec%%:*}; dir=${spec#*:}
  cognicode-guard scan --pack tools/cogni-guard-pilot/bevy-pilot.arch.json --format json "$dir" \
    > "$OUT/scan-arch-$name.json" 2> "$OUT/scan-arch-$name.err"
  echo "arch/$name exit=$? -> $OUT/scan-arch-$name.json"
done

echo "== scan Guard métricas (per-symbol, requiere grafo) =="
cognicode-guard scan --pack tools/cogni-guard-pilot/bevy-pilot.metrics.json --format json \
  --graph-from-source --profile deep_graph crates/editor-bevy/src \
  > "$OUT/scan-metrics-bevy.json" 2> "$OUT/scan-metrics-bevy.err"
echo "metrics/bevy exit=$? -> $OUT/scan-metrics-bevy.json"

echo "== CogniCode (modo tree-sitter, sin --trust-workspace) =="
cognicode overview --format json > "$OUT/cogni-overview.json" 2> "$OUT/cogni-overview.err"
echo "overview exit=$?"
cognicode audit --format json > "$OUT/cogni-audit.json" 2> "$OUT/cogni-audit.err"
echo "audit exit=$?"
for sym in start_engine RuntimeService; do
  cognicode impact --symbol "$sym" --format json > "$OUT/cogni-impact-$sym.json" 2>&1
  echo "impact/$sym exit=$?"
done
echo "== fin: salidas en $OUT =="
