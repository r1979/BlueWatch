#!/usr/bin/env bash
# Live progress view for takeover.sh. Read-only; needs no root.
# Usage: ./watch-takeover.sh [DIR] [refresh-seconds]   (DIR defaults to the newest takeover-*)
# Ctrl+C to leave; the run itself keeps going.
set -uo pipefail
DIR=${1:-$(ls -dt takeover-*/ 2>/dev/null | head -1)}
DIR=${DIR%/}
EVERY=${2:-1}
[ -f "$DIR/run.log" ] || { echo "no run.log in '${DIR}'" >&2; exit 1; }

B=$(tput bold) R=$(tput setaf 1) G=$(tput setaf 2) Y=$(tput setaf 3) D=$(tput dim) X=$(tput sgr0)
trap 'tput cnorm; echo; exit 0' INT TERM
tput civis

bar() {  # done total width
  local d=$1 t=$2 w=$3 f i s=""
  [ "$t" -gt 0 ] || t=1
  f=$(( d * w / t )); [ "$f" -gt "$w" ] && f=$w
  for (( i = 0; i < f; i++ )); do s+="█"; done
  s+="$D"
  for (( i = f; i < w; i++ )); do s+="░"; done
  printf '%s%s%s' "$G" "$s" "$X"
}

while :; do
  head=$(head -1 "$DIR/run.log")
  n=$(grep -oE 'N=[0-9]+' <<<"$head" | cut -d= -f2)
  scen=$(grep -oE 'scenarios [a-z,]+' <<<"$head" | cut -d' ' -f2 | sed 's/,$//')
  modes=$(grep -oE 'modes [a-z,]+' <<<"$head" | cut -d' ' -f2 | sed 's/,$//')
  t0=$(date -d "$(grep -oE '^\[[0-9:]+\]' <<<"$head" | tr -d '[]')" +%s)
  now=$(date +%s); el=$(( now - t0 )); [ "$el" -lt 0 ] && el=$(( el + 86400 ))
  phases=$(awk -v a="$scen" -v b="$modes" 'BEGIN { print split(a, x, ",") * split(b, y, ",") }')
  total=$(( n * phases ))
  done_n=$(( $(wc -l < "$DIR/results.csv") - 1 ))
  state=$(systemctl is-active s01-takeover 2>/dev/null)
  [ -f "$DIR/summary.txt" ] && state="finished"

  out="$(tput clear)${B}S01 takeover run${X}  $DIR  ${D}(refresh ${EVERY}s, Ctrl+C to leave)${X}\n"
  out+="unit: ${state}   elapsed: $(( el / 60 ))m$(( el % 60 ))s"
  if [ "$state" = active ] && [ "$done_n" -gt 0 ] && [ "$done_n" -lt "$total" ]; then
    eta=$(( el * (total - done_n) / done_n ))
    out+="   eta: ~$(( eta / 60 ))m   ($(( el / done_n ))s/iter)"
  fi
  out+="\n\nall    $(bar "$done_n" "$total" 40) ${done_n}/${total}\n\n"
  out+="${B}phase            progress                        pass  fail  rebind  scan-on avg / max${X}\n"
  for m in ${modes//,/ }; do
    for s in ${scen//,/ }; do
      line=$(awk -F, -v m="$m" -v s="$s" 'NR>1 && $1==m && $2==s {
          t++; if ($4=="pass") p++; else f++; if ($10 ~ /rebinds=/) r++
          if ($6 != "") { c++; sum+=$6; if ($6>mx) mx=$6 } }
        END { printf "%d %d %d %d %s %s", t, p, f, r, (c ? sprintf("%.2f", sum/c) : "-"), (c ? sprintf("%.2f", mx) : "-") }' "$DIR/results.csv")
      read -r t p f r avg mx <<<"$line"
      fc=$G; [ "$f" -gt 0 ] && fc=$R
      out+=$(printf '%-6s %-9s %s %3d/%-3d  %s%4d%s  %s%4d%s  %6d  %6s / %s' \
        "$m" "$s" "$(bar "$t" "$n" 24)" "$t" "$n" "$G" "$p" "$X" "$fc" "$f" "$X" "$r" "$avg" "$mx")"\n"
    done
  done
  cur=$(grep -E '^\[[0-9:]+\] +(AutoEnable|[a-z]+ x[0-9]+)' "$DIR/run.log" | tail -2 | sed 's/^\[[0-9:]*\] *//' | tr '\n' ' ')
  out+="\nnow: ${Y}${cur}${X}\n"
  fails=$(grep 'FAIL' "$DIR/run.log" | tail -5)
  out+="\n${B}last failures${X}\n${fails:-${D}none${X}}\n"
  lastlog=$(ls -t "$DIR"/h-*.log 2>/dev/null | head -1)
  if [ -n "$lastlog" ]; then
    out+="\n${B}helper${X} ${D}$(basename "$lastlog")${X}\n"
    out+="$(cut -c16- "$lastlog" | grep -vE '^\] events' | tail -4 | sed "s/^/  /")\n"
  fi
  [ -f "$DIR/summary.txt" ] && out+="\n${B}summary${X}\n$(cat "$DIR/summary.txt")\n"
  printf '%b' "$out"
  [ "$state" = finished ] && { tput cnorm; exit 0; }
  sleep "$EVERY"
done
