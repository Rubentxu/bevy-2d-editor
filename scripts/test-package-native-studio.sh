#!/usr/bin/env bash
# TASK-827 (Studio D01) end-to-end checks for package-native-studio.sh:
# happy transfer with manifest, reopen without the source, second-run
# refusal, missing-dependency and symlink negative controls (no folder,
# no archive left behind), credential/cache/.bsn exclusion with the
# original scene byte-identical, and a real example project
# (examples/lumi/campana/gravedad/project).
#
# Usage: scripts/test-package-native-studio.sh
# Env: CARGO_TARGET_DIR (default <repo>/target), TMPDIR (default /tmp).
# Builds editor-game-plan-cli once when missing.
set -euo pipefail
repo=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$repo"
target_dir=${CARGO_TARGET_DIR:-$repo/target}
plan_cli=${EDITOR_GAME_PLAN_CLI:-$target_dir/debug/editor-game-plan-cli}
if [[ ! -x $plan_cli ]]; then
    cargo build -p editor-application --bin editor-game-plan-cli
    plan_cli=$target_dir/debug/editor-game-plan-cli
fi
[[ -x $plan_cli ]] || { echo "FAIL: plan CLI missing at $plan_cli" >&2; exit 1; }
player=$(realpath "$(command -v ls)")
packager="$repo/scripts/package-native-studio.sh"
export EDITOR_GAME_PLAN_CLI=$plan_cli

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pass=0
ok() { pass=$((pass + 1)); echo "ok $pass - $1"; }
die_test() { echo "FAIL: $*" >&2; exit 1; }

write_fixture() {
    local root=$1
    mkdir -p "$root/scenes" "$root/assets/characters" "$root/logic_graphs" \
             "$root/worlds" "$root/resources" "$root/schemas" "$root/scripts"
    cat > "$root/project.json" <<'JSON'
{"version":"0.1","name":"d01-fixture","scenes":["main","segunda"],
 "schemas":["game.PlayerController"],"active_scene":"main",
 "scene_assets":[{"asset_id":"asset_hero","logical_path":"characters/hero","role":"actor","current_version":1,"tags":[],"created_at":0,"updated_at":0}],
 "worlds":[{"world_id":"w1","logical_path":"worlds/mundo.world.json","current_version":1,"created_at":0,"updated_at":0}],
 "active_world":"w1"}
JSON
    cat > "$root/scenes/main.scene.json" <<'JSON'
{"version":"0.1","scene_id":"main","name":"Main",
 "entities":[{"id":"p1","local_id":"p1","name":"Player","components":[{"type_id":"editor.Sprite2D","values":{"asset":"hero.png"}},{"type_id":"editor.LogicBinding","values":{"asset_id":"logic/jump","version":1}}]}],
 "instances":{"inst1":{"instance_id":"inst1","asset_ref":"characters/hero","asset_version_seen":1,"id_map":{}}}}
JSON
    cat > "$root/scenes/segunda.scene.json" <<'JSON'
{"version":"0.1","scene_id":"segunda","name":"Segunda",
 "entities":[{"id":"p2","local_id":"p2","name":"Player2","components":[{"type_id":"editor.Sprite2D","values":{"asset":"hero.png"}}]}]}
JSON
    cat > "$root/assets/characters/hero.asset.json" <<'JSON'
{"asset_id":"asset_hero","logical_path":"characters/hero","role":"actor","version":1,
 "entities":[{"local_id":"root","local_path":"root","name":"Hero","components":[{"type_id":"editor.Sprite2D","values":{"asset":"hero.png"}}]}]}
JSON
    cat > "$root/logic_graphs/jump.logic.json" <<'JSON'
{"asset_id":"logic_jump","logical_path":"logic/jump","version":1,
 "nodes":[{"node_id":"n1","role":"controller","node_type_id":"controller.if","field_values":{}}],"edges":[]}
JSON
    cat > "$root/worlds/mundo.world.json" <<'JSON'
{"id":"w1","name":"Mundo","version":1,"layout_policy":{"kind":"free"},
 "levels":[{"level_id":"lvl-main","asset_ref":"characters/hero","position":[0,0]}],"links":[],"updated_at":0}
JSON
    cat > "$root/schemas/game.PlayerController.schema.json" <<'JSON'
{"version":"0.1","type_id":"game.PlayerController","display_name":"Player Controller","kind":"simple",
 "auto_spawn":true,"exports_to_bevy":true,
 "fields":[{"name":"speed","field_type":"F32","default":200.0,"constraints":[]}]}
JSON
    printf '\211PNG\r\n\032\n-d01-fixture-hero-' > "$root/resources/hero.png"
    printf '{"source_uri":"imports/hero.png"}' > "$root/resources/hero.png.meta.json"
    printf '\211PNG-wip-not-yet-linked' > "$root/resources/unused-wip.png"
    printf 'right right space\n' > "$root/scripts/win.txt"
}

# T1 happy: every source travels, receipt + plan receipt outside project/.
src="$work/fixture"
write_fixture "$src"
bash "$packager" "$player" "$src" "$work/out" > "$work/t1.stdout" || die_test "T1 packaging failed"
[[ -f $work/out.tar.gz ]] || die_test "T1 archive missing"
grep -qxF "$work/out.tar.gz" "$work/t1.stdout" || die_test "T1 stdout must print the archive path"
for f in assets/characters/hero.asset.json logic_graphs/jump.logic.json worlds/mundo.world.json \
         schemas/game.PlayerController.schema.json resources/hero.png resources/hero.png.meta.json \
         resources/unused-wip.png scripts/win.txt scenes/main.scene.json scenes/segunda.scene.json; do
    cmp -s "$src/$f" "$work/out/project/$f" || die_test "T1 copied file differs or missing: $f"
done
[[ -f $work/out/COPY-RECEIPT.json && -f $work/out/plan-receipt.json ]] || die_test "T1 receipts missing"
[[ ! -e $work/out/project/COPY-RECEIPT.json ]] || die_test "T1 receipt leaked into project/"
python3 - "$work/out/COPY-RECEIPT.json" <<'PY' || die_test "T1 receipt content wrong"
import json, sys
d = json.load(open(sys.argv[1]))
assert d["format"] == "d01-copy-receipt/1", d["format"]
assert d["plan"]["blocking_errors"] == 0 and not d["plan"]["blocked_for_export"]
paths = {f["path"] for f in d["project_files"]}
assert "worlds/mundo.world.json" in paths and "logic_graphs/jump.logic.json" in paths, paths
PY
ok "T1 happy transfer carries asset+logic+world+schema+WIP with receipts outside project/"

# T2 reopen without the source + fingerprint equality + second run refuses.
src_fp=$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['plan']['fingerprint'])" "$work/out/plan-receipt.json")
mv "$src" "$work/fixture-hidden"
"$plan_cli" plan --project-dir "$work/out/project" --template "$player" > "$work/reopen.json" \
    || die_test "T2 plan on copy without source failed"
copy_fp=$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['plan']['fingerprint'])" "$work/reopen.json")
[[ $src_fp == "$copy_fp" ]] || die_test "T2 fingerprint changed across transfer: $src_fp != $copy_fp"
hash_before=$(sha256sum "$work/out/project/scenes/main.scene.json" | cut -d' ' -f1)
if bash "$packager" "$player" "$work/fixture-hidden" "$work/out" >"$work/t2.stdout" 2>"$work/t2.stderr"; then
    die_test "T2 second packaging into the same folder succeeded"
fi
grep -q "Output already exists" "$work/t2.stderr" || die_test "T2 second run refused for the wrong reason"
hash_after=$(sha256sum "$work/out/project/scenes/main.scene.json" | cut -d' ' -f1)
[[ $hash_before == "$hash_after" ]] || die_test "T2 second run overwrote the first copy"
mv "$work/fixture-hidden" "$src"
ok "T2 reopen without source keeps fingerprint; second run refuses without overwriting"

# T3 negative: mandatory dependency absent -> traceable refusal, no delivery.
broken="$work/broken"
cp -R "$src" "$broken"
rm "$broken/resources/hero.png"
if bash "$packager" "$player" "$broken" "$work/out-broken" >"$work/t3.stdout" 2>"$work/t3.stderr"; then
    die_test "T3 packaging with a missing mandatory resource succeeded"
fi
grep -q "hero.png" "$work/t3.stderr" || die_test "T3 refusal does not name the missing resource"
grep -q "unresolved mandatory dependency" "$work/t3.stderr" || die_test "T3 refusal is not traceable"
[[ ! -e $work/out-broken && ! -e $work/out-broken.tar.gz ]] || die_test "T3 left a partial delivery behind"
ok "T3 missing mandatory dependency refuses traceably with no partial delivery"

# T4 negative: symlink escape -> refusal, no delivery.
linked="$work/linked"
cp -R "$src" "$linked"
ln -s /etc/hostname "$linked/resources/escape.png"
if bash "$packager" "$player" "$linked" "$work/out-linked" >"$work/t4.stdout" 2>"$work/t4.stderr"; then
    die_test "T4 packaging with an escaping symlink succeeded"
fi
grep -q "resources/escape.png" "$work/t4.stderr" || die_test "T4 refusal does not name the symlink"
[[ ! -e $work/out-linked && ! -e $work/out-linked.tar.gz ]] || die_test "T4 left a partial delivery behind"
ok "T4 symlink inside the project refuses traceably with no partial delivery"

# T5 exclusions: credentials, progress, editor prefs, caches and a partial
# .bsn never ship; the original scene stays byte-identical.
dirty="$work/dirty"
cp -R "$src" "$dirty"
printf '{"api_key":"x"}' > "$dirty/resources/api_token.json"
printf 'local progress' > "$dirty/resources/progreso.json"
printf '{"stale":true}' > "$dirty/dock-prefs.json"
mkdir -p "$dirty/.cache" "$dirty/node_modules/pkg"
printf 'junk' > "$dirty/.cache/junk.json"
printf 'x' > "$dirty/node_modules/pkg/index.js"
printf 'BSN-PARTIAL-GARBAGE' > "$dirty/scenes/main.bsn"
bash "$packager" "$player" "$dirty" "$work/out-dirty" >"$work/t5.stdout" || die_test "T5 packaging failed"
cmp -s "$dirty/scenes/main.scene.json" "$work/out-dirty/project/scenes/main.scene.json" \
    || die_test "T5 partial BSN replaced the original scene"
for f in resources/api_token.json resources/progreso.json dock-prefs.json scenes/main.bsn .cache/junk.json; do
    [[ ! -e "$work/out-dirty/project/$f" ]] || die_test "T5 excluded file shipped: $f"
done
python3 - "$work/out-dirty/COPY-RECEIPT.json" <<'PY' || die_test "T5 receipt does not record the exclusions"
import json, sys
d = json.load(open(sys.argv[1]))
excluded = {x["path"]: x["reason"] for x in d["excluded"]}
assert excluded.get("resources/api_token.json") == "forbidden", excluded
assert excluded.get("resources/progreso.json") == "forbidden", excluded
assert excluded.get("dock-prefs.json") == "forbidden", excluded
assert excluded.get("scenes/main.bsn") == "extension", excluded
PY
ok "T5 credentials/cache/progress/prefs/partial-BSN excluded and recorded; scene byte-identical"

# T6 real project: LUMI gravedad standalone transfers and reopens clean.
real="$repo/examples/lumi/campana/gravedad/project"
bash "$packager" "$player" "$real" "$work/out-real" >"$work/t6.stdout" || die_test "T6 real project packaging failed"
[[ -f $work/out-real/project/scenes/nivel-1.scene.json && -f $work/out-real/project/campana.json ]] \
    || die_test "T6 real project copy incomplete"
"$plan_cli" plan --project-dir "$work/out-real/project" --template "$player" > "$work/t6-reopen.json" \
    || die_test "T6 reopened real copy does not plan clean"
real_src_fp=$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['plan']['fingerprint'])" "$work/out-real/plan-receipt.json")
real_copy_fp=$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['plan']['fingerprint'])" "$work/t6-reopen.json")
[[ $real_src_fp == "$real_copy_fp" ]] || die_test "T6 real project fingerprint changed across transfer"
ok "T6 real LUMI gravedad project transfers with identical fingerprint"

echo "PASS: $pass checks"
