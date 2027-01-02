#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

# Strict isolated X11 end-to-end test suite for Govor.
# Never modifies your default microphone/speaker or real ~/.local/share/govor data.
# Exits non-zero on ANY failed assertion.

MISSING=()
for tool in Xvfb openbox xdotool xclip pactl paplay xwininfo xprop python3 gst-launch-1.0 dbus-run-session; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    MISSING+=("$tool")
  fi
done
if (( ${#MISSING[@]} > 0 )); then
  echo "FAIL: Missing required E2E tools: ${MISSING[*]}"
  echo "Install safely (does NOT replace PipeWire) with:"
  echo "  sudo apt install -y xvfb openbox xdotool xclip pulseaudio-utils"
  exit 2
fi
python3 -c "import tkinter, sqlite3" >/dev/null 2>&1 || {
  echo "FAIL: python3 requires tkinter and sqlite3"
  exit 2
}

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GOVOR_BIN="${GOVOR_BIN:-$REPO_ROOT/target/release/govor}"
CLI_BIN="${CLI_BIN:-$REPO_ROOT/target/release/govor-cli}"

if [[ ! -x "$GOVOR_BIN" || ! -x "$CLI_BIN" ]]; then
  echo "FAIL: Release binaries not found. Run: cargo build --release --workspace"
  exit 1
fi
for f in audio1.flac audio3.flac; do
  if [[ ! -f "$REPO_ROOT/testdata/$f" ]]; then
    echo "FAIL: Missing $REPO_ROOT/testdata/$f"
    exit 1
  fi
done

TMP_ROOT="$(mktemp -d /tmp/govor-e2e-XXXXXX)"
export XDG_DATA_HOME="$TMP_ROOT/data"
export XDG_CONFIG_HOME="$TMP_ROOT/config"
export XDG_RUNTIME_DIR="$TMP_ROOT/run"
mkdir -p "$XDG_DATA_HOME/govor" "$XDG_CONFIG_HOME/govor" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
export PULSE_SERVER="${PULSE_SERVER:-unix:/run/user/$(id -u)/pulse/native}"
export DISPLAY=":99"

DB_PATH="$XDG_DATA_HOME/govor/govor.sqlite3"
TARGET_FILE="$TMP_ROOT/target_text.txt"
CLEAR_REQ="$TMP_ROOT/clear_req"
SINK_MODULE_ID=""
XVFB_PID=""
WM_PID=""
EDITOR_PID=""
WRAPPER_PID=""
APP_PID=""

pass() { echo "PASS: $*"; }
fail() {
  echo "FAIL: $*" >&2
  if [[ -f "$TMP_ROOT/app.log" ]]; then
    echo "--- app.log tail ---" >&2
    tail -n 25 "$TMP_ROOT/app.log" >&2 || true
  fi
  exit 1
}

stop_govor() {
  if [[ -n "$APP_PID" ]] && kill -0 "$APP_PID" 2>/dev/null; then
    kill "$APP_PID" 2>/dev/null || true
    for _ in $(seq 1 20); do
      kill -0 "$APP_PID" 2>/dev/null || break
      sleep 0.1
    done
    kill -9 "$APP_PID" 2>/dev/null || true
  fi
  if [[ -n "$WRAPPER_PID" ]] && kill -0 "$WRAPPER_PID" 2>/dev/null; then
    kill "$WRAPPER_PID" 2>/dev/null || true
    wait "$WRAPPER_PID" 2>/dev/null || true
  fi
  APP_PID=""
  WRAPPER_PID=""
}

cleanup() {
  local rc=$?
  stop_govor
  for pid in "$EDITOR_PID" "$WM_PID" "$XVFB_PID"; do
    if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  if [[ -n "$SINK_MODULE_ID" ]]; then
    pactl unload-module "$SINK_MODULE_ID" >/dev/null 2>&1 || true
  fi
  rm -rf "$TMP_ROOT"
  exit "$rc"
}
trap cleanup EXIT

REAL_MODELS="$HOME/.local/share/govor/models"
if [[ ! -d "$REAL_MODELS" ]]; then
  fail "Cached models not found at $REAL_MODELS"
fi
ln -s "$REAL_MODELS" "$XDG_DATA_HOME/govor/models"

# Decode sample FLACs into temp 16 kHz mono WAVs.
decode_flac() {
  local src="$1" dst="$2"
  gst-launch-1.0 -q filesrc location="$src" ! decodebin ! audioconvert ! audioresample \
    ! audio/x-raw,rate=16000,channels=1,format=S16LE ! wavenc ! filesink location="$dst"
}
WAV1="$TMP_ROOT/audio1.wav"
WAV3="$TMP_ROOT/audio3.wav"
decode_flac "$REPO_ROOT/testdata/audio1.flac" "$WAV1"
decode_flac "$REPO_ROOT/testdata/audio3.flac" "$WAV3"

# Load isolated virtual sink without touching user default sink/source.
SINK_MODULE_ID="$(pactl load-module module-null-sink sink_name=govor_test sink_properties=device.description=GovorTest)"
echo "[setup] loaded module-null-sink id=$SINK_MODULE_ID"

Xvfb "$DISPLAY" -screen 0 1280x720x24 >/dev/null 2>&1 &
XVFB_PID=$!
sleep 0.5
openbox >/dev/null 2>&1 &
WM_PID=$!
sleep 0.3

# Launch real tkinter target text window that flushes live text to TARGET_FILE.
cat >"$TMP_ROOT/editor.py" <<PY
import os, tkinter as tk
target = "$TARGET_FILE"
clear_req = "$CLEAR_REQ"
root = tk.Tk()
root.title("GovorE2ETarget")
root.geometry("640x320+40+40")
txt = tk.Text(root, wrap="word")
txt.pack(fill="both", expand=True)
txt.focus_set()
def sync():
    if os.path.exists(clear_req):
        os.remove(clear_req)
        txt.delete("1.0", "end")
    val = txt.get("1.0", "end-1c")
    with open(target, "w", encoding="utf-8") as f:
        f.write(val)
    root.after(80, sync)
root.after(80, sync)
root.mainloop()
PY
python3 "$TMP_ROOT/editor.py" >/dev/null 2>&1 &
EDITOR_PID=$!
for _ in $(seq 1 40); do
  EDITOR_WIN="$(xdotool search --name "^GovorE2ETarget$" | head -n 1 || true)"
  [[ -n "$EDITOR_WIN" ]] && break
  sleep 0.1
done
[[ -n "$EDITOR_WIN" ]] || fail "GovorE2ETarget window did not open"

# Helper to find the real `govor` child PID inside dbus-run-session.
find_real_govor_pid() {
  local parent="$1"
  local found=""
  for _ in $(seq 1 40); do
    found="$(pgrep -P "$parent" -x govor | head -n 1 || true)"
    if [[ -n "$found" ]]; then
      echo "$found"
      return 0
    fi
    sleep 0.1
  done
  return 1
}

start_govor() {
  local log="$TMP_ROOT/app.log"
  : >"$log"
  dbus-run-session -- "$GOVOR_BIN" "$@" >"$log" 2>&1 &
  WRAPPER_PID=$!
  APP_PID="$(find_real_govor_pid "$WRAPPER_PID")" || fail "Could not find real govor PID under dbus-run-session ($WRAPPER_PID)"
  [[ "$(cat "/proc/$APP_PID/comm")" == "govor" ]] || fail "APP_PID $APP_PID is not govor"
  for _ in $(seq 1 50); do
    if "$CLI_BIN" status >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.1
  done
  fail "IPC did not become ready for govor ($*)"
}

set_config() {
  local auto_detect="$1"
  python3 - "$DB_PATH" "$auto_detect" <<'PY'
import json, sqlite3, sys
db_path, auto_str = sys.argv[1], sys.argv[2]
auto_val = auto_str == "true"
conn = sqlite3.connect(db_path)
row = conn.execute("SELECT value FROM settings WHERE key = 'app_config'").fetchone()
cfg = json.loads(row[0]) if row else {}
cfg["microphone_id"] = "govor_test.monitor"
cfg["first_run_completed"] = True
cfg["auto_detect_language"] = auto_val
cfg["active_language"] = "hr"
cfg["selected_languages"] = ["hr", "en"]
cfg["cleanup_level"] = "Light"
cfg["show_idle_bar"] = True
cfg["play_sounds"] = False
cfg["push_to_talk"] = {"ctrl": True, "alt": True, "shift": False, "meta": False, "key": "Space"}
conn.execute(
    "INSERT INTO settings (key, value) VALUES ('app_config', ?) "
    "ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    (json.dumps(cfg),),
)
conn.commit()
check = json.loads(conn.execute("SELECT value FROM settings WHERE key = 'app_config'").fetchone()[0])
assert check.get("microphone_id") == "govor_test.monitor", f"mic mismatch: {check.get('microphone_id')}"
print(f"[setup] verified settings.app_config microphone_id={check['microphone_id']} auto_detect={check['auto_detect_language']}")
PY
}

latest_history() {
  python3 - "$DB_PATH" <<'PY'
import json, sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
row = conn.execute(
    "SELECT id, language, status, final_text FROM history ORDER BY created_at DESC LIMIT 1"
).fetchone()
print(json.dumps(row if row else None))
PY
}

count_history_status() {
  local st="$1"
  python3 - "$DB_PATH" "$st" <<'PY'
import sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
print(conn.execute("SELECT COUNT(*) FROM history WHERE status = ?", (sys.argv[2],)).fetchone()[0])
PY
}

history_count() {
  python3 - "$DB_PATH" <<'PY'
import sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
print(conn.execute("SELECT COUNT(*) FROM history").fetchone()[0])
PY
}

measure_cpu_pct() {
  local pid="$1" secs="${2:-5}"
  local hz t1 t2
  hz="$(getconf CLK_TCK)"
  t1="$(awk '{print $14 + $15}' "/proc/$pid/stat")"
  sleep "$secs"
  t2="$(awk '{print $14 + $15}' "/proc/$pid/stat")"
  awk -v d="$((t2 - t1))" -v hz="$hz" -v s="$secs" 'BEGIN { printf "%.2f", (d / hz / s) * 100.0 }'
}

clear_editor() {
  touch "$CLEAR_REQ"
  sleep 0.25
  xdotool windowactivate --sync "$EDITOR_WIN"
  xdotool click 1
  sleep 0.1
}

dictate_file() {
  local wav="$1"
  local before_cnt after_cnt
  before_cnt="$(history_count)"
  xdotool windowactivate --sync "$EDITOR_WIN"
  sleep 0.15
  xdotool keydown Control_L Alt_L space
  sleep 0.25
  paplay --device=govor_test "$wav"
  sleep 0.15
  xdotool keyup space Alt_L Control_L
  for _ in $(seq 1 80); do
    after_cnt="$(history_count)"
    if (( after_cnt > before_cnt )); then
      sleep 0.45
      return 0
    fi
    sleep 0.1
  done
  fail "Timed out waiting for dictation history row (before=$before_cnt)"
}

govor_map_state() {
  xwininfo -name Govor 2>/dev/null | awk -F': ' '/Map State:/ {print $2}' | tr -d '[:space:]' || echo "Missing"
}

# 0. Initialize DB schema and seed settings strictly verifying test mic.
start_govor --hidden
sleep 0.4
stop_govor
set_config false

# 1. --hidden startup: map state MUST be IsUnMapped at 0.5s and 3s, IPC immediate, idle CPU < 1%.
start_govor --hidden
sleep 0.5
MAP_05="$(govor_map_state)"
[[ "$MAP_05" == "IsUnMapped" ]] || fail "--hidden window map state at 0.5s was '$MAP_05' (expected IsUnMapped)"
STATUS_OUT="$("$CLI_BIN" status)"
echo "  status: $STATUS_OUT"
sleep 1.5
CPU_HIDDEN="$(measure_cpu_pct "$APP_PID" 5)"
MAP_30="$(govor_map_state)"
[[ "$MAP_30" == "IsUnMapped" ]] || fail "--hidden window map state at 5.5s was '$MAP_30' (expected IsUnMapped)"
awk -v c="$CPU_HIDDEN" 'BEGIN { exit (c < 1.0) ? 0 : 1 }' \
  || fail "hidden idle CPU was ${CPU_HIDDEN}% (expected < 1.0%)"
pass "1. --hidden stays IsUnMapped (0.5s=$MAP_05, 5.5s=$MAP_30), IPC='$STATUS_OUT', CPU=${CPU_HIDDEN}%"
stop_govor

# 2. Open window: idle CPU < 1%, real shortcut dictation of audio1.flac (Fix #9: no false period!).
start_govor
sleep 0.6
MAP_OPEN="$(govor_map_state)"
[[ "$MAP_OPEN" == "IsViewable" ]] || fail "open window map state was '$MAP_OPEN' (expected IsViewable)"
sleep 1.5
CPU_OPEN="$(measure_cpu_pct "$APP_PID" 5)"
awk -v c="$CPU_OPEN" 'BEGIN { exit (c < 1.0) ? 0 : 1 }' \
  || fail "open idle CPU was ${CPU_OPEN}% (expected < 1.0%)"
clear_editor
dictate_file "$WAV1"
EDITOR_TXT="$(cat "$TARGET_FILE")"
HIST_TXT="$(latest_history | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d[3] if d else "")')"
echo "  editor='$EDITOR_TXT' | history='$HIST_TXT'"
[[ "$HIST_TXT" != *"Prva."* ]] || fail "Fix #9 regression: 'točka' turned into period: '$HIST_TXT'"
[[ "$HIST_TXT" == *"točka"* ]] || fail "Expected 'točka' preserved in '$HIST_TXT'"
[[ "$EDITOR_TXT" == "$HIST_TXT" ]] || fail "Editor text '$EDITOR_TXT' != history '$HIST_TXT'"
pass "2. Open window CPU=${CPU_OPEN}%, audio1.flac pasted accurately without false period"

# 3. Minimized window: real shortcut dictation still lands in editor.
GOVOR_WIN="$(xdotool search --name "^Govor$" | head -n 1 || true)"
[[ -n "$GOVOR_WIN" ]] || fail "Could not find Govor X11 window ID"
xdotool windowminimize "$GOVOR_WIN"
sleep 0.3
clear_editor
dictate_file "$WAV1"
EDITOR_TXT="$(cat "$TARGET_FILE")"
[[ "$EDITOR_TXT" == *"točka"* ]] || fail "Minimized dictation did not land in editor: '$EDITOR_TXT'"
pass "3. Minimized window dictation landed in GovorE2ETarget"

# 4. Closed window via Alt+F4: app MUST stay alive, then dictate still works.
xdotool windowactivate --sync "$GOVOR_WIN"
sleep 0.2
xdotool key Alt+F4
sleep 0.5
kill -0 "$APP_PID" 2>/dev/null || fail "Closing Govor with Alt+F4 killed PID $APP_PID"
MAP_CLOSED="$(govor_map_state)"
echo "  after Alt+F4: pid=$APP_PID alive, map_state=$MAP_CLOSED"
clear_editor
dictate_file "$WAV1"
EDITOR_TXT="$(cat "$TARGET_FILE")"
[[ "$EDITOR_TXT" == *"točka"* ]] || fail "Post-Alt+F4 dictation did not land in editor: '$EDITOR_TXT'"
pass "4. Alt+F4 kept Govor alive (map_state=$MAP_CLOSED) and dictation worked"

# 5. Consecutive dictations & Enter reset (Fix B).
clear_editor
dictate_file "$WAV1"
dictate_file "$WAV1"
TXT_TWO="$(cat "$TARGET_FILE")"
echo "  two consecutive='$TXT_TWO'"
[[ "$TXT_TWO" == *". P"* ]] || fail "Expected space between consecutive dictations, got: '$TXT_TWO'"
xdotool windowactivate --sync "$EDITOR_WIN"
xdotool key Return
sleep 0.15
dictate_file "$WAV1"
LINE2="$(tail -n 1 "$TARGET_FILE")"
echo "  line after Enter='$LINE2'"
[[ "$LINE2" != " "* ]] || fail "Fix B regression: line after Enter started with space: '$LINE2'"
pass "5. Consecutive dictations spaced, and Enter reset prevents leading space"

# 6. Multi-format clipboard PNG preserved across dictation.
PNG_PATH="$TMP_ROOT/test.png"
printf '\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15c4\x00\x00\x00\x0aIDATx\x9cc\x00\x01\x00\x00\x05\x00\x01\r\n-\xb4\x00\x00\x00\x00IEND\xaeB`\x82' >"$PNG_PATH"
xclip -selection clipboard -t image/png -i "$PNG_PATH"
sleep 0.2
clear_editor
dictate_file "$WAV1"
TARGETS_AFTER="$(xclip -selection clipboard -t TARGETS -o 2>/dev/null | tr '\n' ' ' || true)"
[[ "$TARGETS_AFTER" == *"image/png"* ]] || fail "image/png lost after dictation (targets: $TARGETS_AFTER)"
xclip -selection clipboard -t image/png -o >"$TMP_ROOT/after.png"
cmp -s "$PNG_PATH" "$TMP_ROOT/after.png" || fail "Restored PNG bytes differ from original"
pass "6. Clipboard image/png preserved byte-for-byte after dictation"

# 7. Cancel (Escape) without Undo deletes WAV cleanly (no orphan recovery!).
"$CLI_BIN" start >/dev/null
sleep 0.2
paplay --device=govor_test "$WAV1" &
PLAY_PID=$!
sleep 0.4
"$CLI_BIN" cancel >/dev/null
kill "$PLAY_PID" 2>/dev/null || true
wait "$PLAY_PID" 2>/dev/null || true
sleep 4.5
LEFT_WAVS="$(find "$XDG_DATA_HOME/govor/recordings" -name '*.wav' | wc -l)"
[[ "$LEFT_WAVS" -eq 0 ]] || fail "Cancelled recording WAV not deleted after Undo expiry ($LEFT_WAVS left)"
pass "7. Cancel without Undo deleted WAV after expiry"

# 7b. Cancel WITH Undo click on the 44 px high Undo overlay processes the cancelled recording.
clear_editor
UNDO_BEFORE="$(history_count)"
"$CLI_BIN" start >/dev/null
sleep 0.2
paplay --device=govor_test "$WAV1"
sleep 0.2
"$CLI_BIN" cancel >/dev/null
sleep 0.4
UNDO_WIN=""
for _ in $(seq 1 20); do
  UNDO_WIN="$(xwininfo -root -tree | awk '/ [0-9]+x44\+/ {print $1; exit}' || true)"
  [[ -n "$UNDO_WIN" ]] && break
  sleep 0.1
done
[[ -n "$UNDO_WIN" ]] || fail "Could not locate Undo overlay window (44 px high)"
UGEOM="$(xwininfo -id "$UNDO_WIN" | awk '/Absolute upper-left X:/ {x=$4} /Absolute upper-left Y:/ {y=$4} /Width:/ {w=$2} END {print x, y, w}')"
read -r UX UY UW <<<"$UGEOM"
xdotool mousemove --sync $((UX + UW - 68)) $((UY + 22)) click 1
for _ in $(seq 1 60); do
  UNDO_AFTER="$(history_count)"
  if (( UNDO_AFTER > UNDO_BEFORE )); then
    break
  fi
  sleep 0.1
done
(( UNDO_AFTER > UNDO_BEFORE )) || fail "Clicking Undo did not process cancelled recording"
sleep 0.5
UNDO_TXT="$(latest_history | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d[3] if d else "")')"
[[ "$UNDO_TXT" == *"točka"* ]] || fail "Undo transcription unexpected: '$UNDO_TXT'"
pass "7b. Cancel WITH Undo click transcribed cancelled recording ('$UNDO_TXT')"

# 8. kill -9 while recording -> restart -> recovered history entry.
REC_BEFORE="$(count_history_status recovered)"
"$CLI_BIN" start >/dev/null
sleep 0.2
paplay --device=govor_test "$WAV1" &
PLAY_PID=$!
sleep 0.5
kill -9 "$APP_PID"
wait "$WRAPPER_PID" 2>/dev/null || true
APP_PID=""
WRAPPER_PID=""
kill "$PLAY_PID" 2>/dev/null || true
wait "$PLAY_PID" 2>/dev/null || true
start_govor --hidden
sleep 0.5
REC_AFTER="$(count_history_status recovered)"
(( REC_AFTER > REC_BEFORE )) || fail "Expected recovered row after kill -9 (before=$REC_BEFORE after=$REC_AFTER)"
pass "8. kill -9 while recording produced recovered History row on restart"
stop_govor

# 9. Auto-detection (tinylid) loads on startup after restart (Fix #8).
set_config true
start_govor --hidden
sleep 0.6
clear_editor
dictate_file "$WAV3"
HIST_LANG="$(latest_history | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d[1] if d else "")')"
echo "  auto-detect language for audio3.flac='$HIST_LANG'"
[[ "$HIST_LANG" == "en" ]] || fail "Fix #8 failed: expected tinylid to switch to 'en' after restart, got '$HIST_LANG'"
pass "9. Auto-detect (tinylid) loaded on startup and switched audio3.flac to 'en'"

# 10. Floating bar centering check on 1280x720 Xvfb (Fix #13).
OVL_ID="$(xwininfo -root -tree | awk '/ 96x16\+/ {print $1; exit}' || true)"
if [[ -n "$OVL_ID" ]]; then
  GEOM="$(xwininfo -id "$OVL_ID" | awk '/Absolute upper-left X:/ {x=$4} /Width:/ {w=$2} END {print x, w}')"
  read -r OX OW <<<"$GEOM"
  CENTER=$((OX + OW / 2))
  DIFF=$((CENTER - 640))
  (( DIFF < 0 )) && DIFF=$((-DIFF))
  echo "  idle overlay geom: x=$OX w=$OW center=$CENTER"
  (( DIFF <= 2 )) || fail "Overlay center $CENTER is not within +-2 px of 640 (x=$OX w=$OW)"
  pass "10. Floating bar centered at $CENTER px on 1280 px screen"
else
  fail "Could not locate idle overlay window (96x16) in xwininfo -root -tree"
fi

# 11. Command Mode with AI off refuses and pastes nothing (Fix #10).
clear_editor
xdotool windowactivate --sync "$EDITOR_WIN"
sleep 0.15
xdotool keydown Control_L Alt_L c
sleep 0.25
paplay --device=govor_test "$WAV1"
sleep 0.15
xdotool keyup c Alt_L Control_L
sleep 1.5
CMD_TXT="$(cat "$TARGET_FILE")"
CMD_STATUS="$("$CLI_BIN" status)"
echo "  command mode (AI off): status='$CMD_STATUS' editor='$CMD_TXT'"
[[ -z "$CMD_TXT" ]] || fail "Fix #10 regression: Command Mode with AI off pasted '$CMD_TXT'"
[[ "$CMD_STATUS" == *"Command Mode needs local AI"* || "$CMD_STATUS" == *"[Error"* ]] \
  || fail "Expected Error status for Command Mode with AI off, got: '$CMD_STATUS'"
pass "11. Command Mode with AI off showed error and pasted nothing"

echo "=== ALL 12 E2E SCENARIOS PASSED ==="
