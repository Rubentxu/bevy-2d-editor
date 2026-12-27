#!/usr/bin/env bash
# TASK-640 — real-device listening check for the campaign cue WAVs.
#
# TASK-584 proved event -> WAV -> AudioPlayer but declared audible
# playback NOT_RUN (headless). This script executes the real thing
# on a host with an output device and records evidence; synthesis
# without a device is reported as NOT_RUN, never as listening.
#
# Legs (all foreground, every child waited for; no players or
# windows are left running):
#   1. Host inventory: default sink, sinks, ALSA playback devices,
#      hashes + durations of the committed package WAVs.
#   2. Direct: each package WAV played once through aplay (ALSA
#      default -> PipeWire/Pulse -> default sink) while sink-inputs
#      are polled live.
#   3. Bevy: the ignored probe in
#      crates/editor-bevy/tests/task640_real_listening.rs (same
#      AudioPlugin stack and AudioPlayer/ONCE spawn play-window
#      uses) run under live sink-input polling. The probe itself
#      fails unless each cue sink is consumed in real time by the
#      default output device.
#
# Exact manual equivalent (repo root):
#   bld rust cargo test -p editor-bevy --test task640_real_listening -- --ignored --nocapture
#   aplay examples/lumi/campana/audio/salto.wav
#
# Exit: 0 only if both playback legs reach the real default sink.
# Missing tools/devices are named as the cause (exit 2 inventory,
# exit 1 playback) — never upgraded to a pass.
set -u
cd "$(dirname "$0")/.." || exit 2
fail=0

echo "TASK640 host_date_utc=$(date -u +%Y-%m-%dT%H:%M:%SZ) host=$(hostname)"
for tool in pactl aplay python3; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "TASK640-RESULT FAIL cause=missing_tool tool=$tool (install it or declare NOT_RUN audible)"
    exit 2
  fi
done

echo "== pactl info (skim) =="
pactl info 2>&1 | grep -E "Servidor|Server|Destino por defecto|Default sink|Especificación de muestra|Sample spec" || true
echo "TASK640 default_sink=$(pactl get-default-sink 2>&1)"
echo "== sinks =="
pactl list sinks short 2>&1
echo "== ALSA playback devices =="
aplay -l 2>&1
echo "== package WAVs =="
sha256sum examples/lumi/campana/audio/*.wav
python3 - <<'PY'
import contextlib, wave
for slug in ["salto", "recogida", "victoria"]:
    p = f"examples/lumi/campana/audio/{slug}.wav"
    with contextlib.closing(wave.open(p, "rb")) as w:
        print(f"TASK640 wav={slug} ch={w.getnchannels()} sw={w.getsampwidth()} "
              f"rate={w.getframerate()} frames={w.getnframes()} "
              f"dur_ms={w.getnframes()/w.getframerate()*1000:.0f}")
PY

#--- shared python poller: mode=direct plays WAVs; mode=bevy runs probe
run_poller() {
  python3 - "$1" <<'PY'
import shutil, subprocess, sys, time

mode = sys.argv[1]

def sink_inputs():
    r = subprocess.run(["pactl", "list", "sink-inputs", "short"],
                       capture_output=True, text=True)
    return [l for l in r.stdout.splitlines() if l.strip()]

def poll_while(proc):
    seen = {}
    t0 = time.monotonic()
    while proc.poll() is None:
        now = time.monotonic() - t0
        for line in sink_inputs():
            iid = line.split("\t")[0]
            if iid in seen:
                seen[iid][1] = now
                seen[iid][2] = line
            else:
                seen[iid] = [now, now, line]
        time.sleep(0.02)
    return seen

def report(tag, seen):
    for iid, (f, l, line) in sorted(seen.items()):
        print(f"TASK640 {tag} input={iid} first={f:.2f}s last={l:.2f}s "
              f"seen_for={l - f:.2f}s line={line!r}", flush=True)

ok = True
if mode == "direct":
    for slug in ["salto", "recogida", "victoria"]:
        path = f"examples/lumi/campana/audio/{slug}.wav"
        proc = subprocess.Popen(["aplay", "-q", path],
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            seen = poll_while(proc)
        finally:
            if proc.poll() is None:
                proc.terminate()
        _, err = proc.communicate()
        report(f"direct:{slug}", seen)
        good = proc.returncode == 0 and bool(seen)
        print(f"TASK640 direct:{slug} exit={proc.returncode} stderr={err.strip()!r} "
              f"inputs={len(seen)} {'OK' if good else 'FAILED'}", flush=True)
        ok = ok and good
elif mode == "bevy":
    bld = shutil.which("bld")
    cmd = ([bld, "rust"] if bld else []) + [
        "cargo", "test", "-p", "editor-bevy", "--test", "task640_real_listening",
        "--", "--ignored", "--nocapture", "--exact",
        "cue_wavs_are_consumed_in_real_time_by_the_default_device"]
    print("TASK640 bevy_cmd=" + " ".join(cmd), flush=True)
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        seen = poll_while(proc)
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=15)
            except subprocess.TimeoutExpired:
                proc.kill()
    out = proc.stdout.read() if proc.stdout else ""
    for line in out.splitlines():
        if "TASK640" in line or "test result:" in line:
            print(line, flush=True)
    report("bevy", seen)
    good = proc.returncode == 0 and bool(seen) and "TASK640 cue=victoria" in out
    print(f"TASK640 bevy exit={proc.returncode} inputs={len(seen)} "
          f"{'OK' if good else 'FAILED'}", flush=True)
    ok = good
else:
    print(f"TASK640 unknown mode {mode!r}", file=sys.stderr)
    sys.exit(2)
sys.exit(0 if ok else 1)
PY
}

echo "== leg 2: direct package WAVs -> default sink (aplay) =="
run_poller direct || fail=1

echo "== leg 3: Bevy AudioPlugin probe (play-window stack) =="
run_poller bevy || fail=1

echo "== sinks after =="
pactl list sinks short 2>&1
leftovers=$(pgrep -a -x aplay || true)
if [ -n "$leftovers" ]; then
  echo "TASK640-RESULT FAIL cause=leftover_aplay detail=$leftovers"
  fail=1
fi

if [ "$fail" -eq 0 ]; then
  echo "TASK640-RESULT PASS direct+bevy reached the real default sink (see TASK640 lines above)"
else
  echo "TASK640-RESULT FAIL see leg lines above; no-device/synthetic results are NOT_RUN audible, never a pass"
fi
exit "$fail"
