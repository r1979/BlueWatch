#!/usr/bin/env bash
# S01 takeover tests (docs/p0/s01.md, procedure step 6). Run as root on the Pi.
#
# Scenarios, each N times, first with AutoEnable=false, then with AutoEnable=true:
#   kill     helper scanning -> kill -9 -> kernel re-registers the dongle -> next helper takes it
#   restart  helper scanning -> systemctl restart bluetooth -> helper must keep scanning
#   replug   USB re-enumeration (authorized 0 -> 1) -> new hciN -> helper takes it at once
#
# "replug" is a software re-enumeration, not a physical unplug: same port, same power.
# A takeover passes when the helper exits 0 (or reached "scan on" for kill) and saw >= 1 report.
#
# Usage: sudo ./takeover.sh [-n N] [-d VID:PID] [-s kill,restart,replug] [-m false,true] [-o DIR] [-x "HELPER FLAGS"]
# mgmt is queried through the helper (`--list`): btmgmt hangs when stdin is not a terminal.
# Restores /etc/bluetooth/main.conf on exit. Results: DIR/results.csv and DIR/summary.txt.
set -uo pipefail

N=100
DEV="0b05:190e"
SCENARIOS="kill,restart,replug"
MODES="false,true"
OUT="./takeover-$(date +%Y%m%d-%H%M%S)"
HELPER="$(dirname "$(readlink -f "$0")")/s01-hci-userchannel"
CONF=/etc/bluetooth/main.conf
XFLAGS=""

while getopts "n:d:s:m:o:h:x:" o; do
  case $o in
    n) N=$OPTARG ;; d) DEV=$OPTARG ;; s) SCENARIOS=$OPTARG ;; m) MODES=$OPTARG ;;
    o) OUT=$OPTARG ;; h) HELPER=$OPTARG ;; x) XFLAGS=$OPTARG ;;
    *) sed -n '2,15p' "$0"; exit 2 ;;
  esac
done
[ "$(id -u)" = 0 ] || { echo "run as root" >&2; exit 2; }
[ -x "$HELPER" ] || { echo "helper not found: $HELPER" >&2; exit 2; }
VID=${DEV%%:*}; PID=${DEV##*:}
mkdir -p "$OUT"
CSV="$OUT/results.csv"
echo "mode,scenario,iter,result,bind_attempts,scan_on_s,reports,rfkill_was_blocked,reappear_s,detail" > "$CSV"

log() { echo "[$(date +%T)] $*" | tee -a "$OUT/run.log" >&2; }
secs_since() { local d=$(( $(date +%s%N) - $1 )); printf "%d.%03d" $(( d / 1000000000 )) $(( d / 1000000 % 1000 )); }

# ---------- dongle lookup ----------
usb_dev() {  # prints the sysfs USB device dir of the dongle
  for d in /sys/bus/usb/devices/*; do
    [ -f "$d/idVendor" ] || continue
    [ "$(cat "$d/idVendor")" = "$VID" ] && [ "$(cat "$d/idProduct")" = "$PID" ] && { echo "$d"; return 0; }
  done
  return 1
}
hci_index() {  # prints N of the dongle's hciN
  local d h; d=$(usb_dev) || return 1
  h=$(ls -d "$d"/*/bluetooth/hci* 2>/dev/null | head -1) || return 1
  [ -n "$h" ] || return 1
  basename "$h" | sed 's/^hci//'
}
wait_hci() {  # wait up to $1 s for the dongle's hci to exist; sets HCI_IDX and REAPPEAR
  local t0 i; t0=$(date +%s%N)
  for _ in $(seq 1 $(( $1 * 10 ))); do
    if i=$(hci_index); then REAPPEAR=$(secs_since "$t0"); HCI_IDX=$i; return 0; fi
    sleep 0.1
  done
  return 1
}
wait_mgmt() {  # wait up to $2 s until mgmt lists hci$1 again (kernel re-registered it); sets REAPPEAR
  local t0; t0=$(date +%s%N)
  for _ in $(seq 1 $(( $2 * 5 ))); do
    timeout 3 "$HELPER" --list 2>/dev/null | grep -qx "$1" && { REAPPEAR=$(secs_since "$t0"); return 0; }
    sleep 0.2
  done
  return 1
}
unblock_rfkill() {  # sets RFKILL_WAS=1 if the dongle's hci was soft-blocked, then unblocks it
  local idx=$1 r; RFKILL_WAS=0
  for r in /sys/class/rfkill/rfkill*; do
    [ "$(cat "$r/name")" = "hci$idx" ] || continue
    if [ "$(cat "$r/soft")" = 1 ]; then RFKILL_WAS=1; echo 0 > "$r/soft"; fi
  done
}

# ---------- helper runs ----------
# start_helper IDX SECONDS LOGFILE -> sets HPID
start_helper() {
  # shellcheck disable=SC2086 # XFLAGS is a word list on purpose
  "$HELPER" "$1" "${3%.log}.pcapng" "$2" --stats=1 $XFLAGS > "$3" 2>&1 &
  HPID=$!
}
wait_scan_on() {  # wait up to $2 s for "scan on" in log $1; sets SCAN_ON_S
  local t0; t0=$(date +%s%N)
  for _ in $(seq 1 $(( $2 * 10 ))); do
    grep -q "scan on" "$1" && { SCAN_ON_S=$(secs_since "$t0"); return 0; }
    grep -q "error:" "$1" && return 1
    sleep 0.1
  done
  return 1
}
reports_in() {  # last "adv A ext_adv E" in log -> A+E
  grep -oE "adv [0-9]+ ext_adv [0-9]+" "$1" | tail -1 | awk '{print $2 + $4}'
}
attempts_in() { grep -oE "attempt [0-9]+" "$1" | tail -1 | awk '{print $2}'; }
rebinds() {
  local n u; n=$(grep -c "rebinding" "$1"); u=$(grep -c "USB reset of" "$1")
  [ "$n" -gt 0 ] && echo "rebinds=$n${u:+ usb_resets=$u}" | sed 's/ usb_resets=0$//'
}

record() {  # mode scenario iter result detail
  local r=${RESULT_REPORTS:-0}
  echo "$1,$2,$3,$4,${BIND_ATT:-},${SCAN_ON_S:-},$r,${RFKILL_WAS:-0},${REAPPEAR:-},\"$5\"" >> "$CSV"
  [ "$4" = pass ] || log "FAIL $1/$2/$3: $5"
}

# ---------- scenarios ----------
one_kill() {  # mode iter
  local idx l="$OUT/h-$1-kill-$2.log"
  BIND_ATT= SCAN_ON_S= RESULT_REPORTS=0 RFKILL_WAS=0 REAPPEAR=
  wait_hci 15 || { record "$1" kill "$2" fail "dongle hci did not appear"; return; }
  idx=$HCI_IDX
  unblock_rfkill "$idx"
  start_helper "$idx" 30 "$l"
  if ! wait_scan_on "$l" 10; then
    wait "$HPID" 2>/dev/null; BIND_ATT=$(attempts_in "$l")
    record "$1" kill "$2" fail "$(grep -m1 error: "$l" || echo 'no scan on within 10 s')"; return
  fi
  BIND_ATT=$(attempts_in "$l")
  sleep 2.5
  RESULT_REPORTS=$(reports_in "$l")
  kill -9 "$HPID"; wait "$HPID" 2>/dev/null
  # the kernel re-registers the controller once the user channel closes (a USB reset during
  # the run may have given it a new index)
  { wait_hci 15 && wait_mgmt "$HCI_IDX" 15; } || { record "$1" kill "$2" fail "not back in mgmt after kill"; return; }
  if [ "${RESULT_REPORTS:-0}" -gt 0 ]; then record "$1" kill "$2" pass "$(rebinds "$l")"
  else record "$1" kill "$2" fail "no reports before kill"; fi
}

one_restart() {
  local idx l="$OUT/h-$1-restart-$2.log" before after
  BIND_ATT= SCAN_ON_S= RESULT_REPORTS=0 RFKILL_WAS=0 REAPPEAR=
  wait_hci 15 || { record "$1" restart "$2" fail "dongle hci did not appear"; return; }
  idx=$HCI_IDX
  unblock_rfkill "$idx"
  start_helper "$idx" 8 "$l"
  if ! wait_scan_on "$l" 10; then
    wait "$HPID" 2>/dev/null; BIND_ATT=$(attempts_in "$l")
    record "$1" restart "$2" fail "$(grep -m1 error: "$l" || echo 'no scan on within 10 s')"; return
  fi
  BIND_ATT=$(attempts_in "$l")
  sleep 1.5
  before=$(reports_in "$l"); before=${before:-0}
  systemctl restart bluetooth
  wait "$HPID"; local rc=$?
  after=$(reports_in "$l"); after=${after:-0}
  RESULT_REPORTS=$after
  if [ "$rc" != 0 ]; then
    record "$1" restart "$2" fail "helper exit $rc: $(grep -m1 error: "$l")"
  elif [ "$after" -le "$before" ]; then
    record "$1" restart "$2" fail "no reports after bluetoothd restart ($before -> $after)"
  else record "$1" restart "$2" pass "$(rebinds "$l")"; fi
  wait_mgmt "$idx" 15 || log "warn: hci$idx not back in mgmt after restart run"
}

one_replug() {
  local idx d l="$OUT/h-$1-replug-$2.log"
  BIND_ATT= SCAN_ON_S= RESULT_REPORTS=0 RFKILL_WAS=0 REAPPEAR=
  d=$(usb_dev) || { record "$1" replug "$2" fail "dongle not on USB"; return; }
  echo 0 > "$d/authorized"; sleep 1; echo 1 > "$d/authorized"
  wait_hci 15 || { record "$1" replug "$2" fail "hci did not appear after re-enumeration"; return; }
  idx=$HCI_IDX
  unblock_rfkill "$idx"
  # start at once: races bluetoothd (and, with AutoEnable=true, its power-on)
  start_helper "$idx" 4 "$l"
  wait "$HPID"; local rc=$?
  BIND_ATT=$(attempts_in "$l"); SCAN_ON_S=; RESULT_REPORTS=$(reports_in "$l")
  if [ "$rc" != 0 ]; then record "$1" replug "$2" fail "helper exit $rc: $(grep -m1 error: "$l")"
  elif [ "${RESULT_REPORTS:-0}" -gt 0 ]; then record "$1" replug "$2" pass "$(rebinds "$l")"
  else record "$1" replug "$2" fail "no reports"; fi
  wait_mgmt "$idx" 15 || log "warn: hci$idx not back in mgmt after replug run"
}

# ---------- AutoEnable ----------
cp -a "$CONF" "$OUT/main.conf.orig"
restore() {
  [ -n "${HPID:-}" ] && kill -9 "$HPID" 2>/dev/null
  cp -a "$OUT/main.conf.orig" "$CONF" && systemctl restart bluetooth
  log "restored $CONF, bluetoothd restarted"
}
trap restore EXIT
trap 'exit 130' INT TERM

set_autoenable() {
  cp -a "$OUT/main.conf.orig" "$CONF"
  sed -i '/^[[:space:]]*AutoEnable[[:space:]]*=/d' "$CONF"
  sed -i "/^\[Policy\]/a AutoEnable=$1" "$CONF"
  grep -q "^AutoEnable=$1" "$CONF" || { log "could not set AutoEnable in $CONF"; exit 1; }
  systemctl restart bluetooth; sleep 2
}

log "helper $HELPER${XFLAGS:+ ($XFLAGS)}, dongle $DEV, N=$N, scenarios $SCENARIOS, modes $MODES -> $OUT"
for mode in ${MODES//,/ }; do
  set_autoenable "$mode"
  log "AutoEnable=$mode"
  for sc in ${SCENARIOS//,/ }; do
    log "  $sc x$N"
    for i in $(seq 1 "$N"); do "one_$sc" "$mode" "$i"; done
  done
done

{
  echo "mode scenario pass/total  rfkill-unblocks  bind-on-attempt-1  runs-with-rebind"
  awk -F, 'NR>1 { k=$1" "$2; t[k]++; if ($4=="pass") p[k]++; if ($8==1) r[k]++; if ($5==1) a[k]++; if ($10 ~ /rebinds=/) b[k]++ }
           END { for (k in t) printf "%s %d/%d %d %d %d\n", k, p[k], t[k], r[k], a[k], b[k] }' "$CSV" | sort
} | tee "$OUT/summary.txt"
