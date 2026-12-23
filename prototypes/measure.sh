#!/usr/bin/env bash
# usage: measure.sh <label> <command> [args...]  — 3 runs, isolated XDG dirs, whole session PSS + idle CPU
label=$1; shift
S=$(mktemp -d)
tck=$(getconf CLK_TCK)
ticks() { local t=0 p; for p in "$@"; do t=$((t + $(awk '{print $14+$15}' /proc/$p/stat 2>/dev/null || echo 0))); done; echo $t; }
for run in 1 2 3; do
  H=$(mktemp -d "$S/xdg.XXXX")
  XDG_CONFIG_HOME=$H/config XDG_DATA_HOME=$H/data XDG_CACHE_HOME=$H/cache setsid "$@" >"$S/$label.log" 2>&1 </dev/null &
  sleep 1; lead=$!
  sleep 11
  pids=$(ps -o pid= -s "$lead" | tr '\n' ' ')
  [ -z "$pids" ] && { echo "$label run$run: process gone"; tail -5 "$S/$label.log"; continue; }
  pss=0; n=0
  for p in $pids; do v=$(awk '/^Pss:/{print $2}' /proc/$p/smaps_rollup 2>/dev/null); [ -n "$v" ] && { pss=$((pss+v)); n=$((n+1)); }; done
  a=$(ticks $pids); sleep 10; b=$(ticks $pids)
  echo "$label run$run: PSS_kB=$pss procs=$n cpu_ms_per_10s=$(( (b-a)*1000/tck ))"
  kill -- -"$lead" 2>/dev/null; sleep 2
  rm -rf "$H"
done
