#!/usr/bin/bash
# run every scenario in tools/contract/scenarios/*.json (or a filtered subset)
# usage: runwrites.sh [substring-filter]
cd "$(dirname "$0")/../.."

# staleness guard: a silently-failed or outdated cargo build makes every verdict
# meaningless (this bit us once — see P1P2_STATE.md checkpoint 8). Refuse to run
# when the app exe is missing or older than any rust source file.
EXE=target/x86_64-pc-windows-gnu/debug/silvernia.exe
if [ ! -f "$EXE" ]; then
  echo "runwrites: $EXE missing — build first (cargo build -p silvernia --target x86_64-pc-windows-gnu)" >&2
  exit 2
fi
newest_src=$(find app/src crates/silvernia-core/src src -name '*.rs' -newer "$EXE" -print -quit 2>/dev/null)
if [ -n "$newest_src" ]; then
  echo "runwrites: $EXE is older than $newest_src — rebuild before running the batch" >&2
  exit 2
fi
pass=0; diffc=0; errc=0
declare -a rows
for f in tools/contract/scenarios/*.json; do
  base=$(basename "$f" .json)
  if [ -n "$1" ] && [[ "$base" != *"$1"* ]]; then continue; fi
  out=$(node tools/contract/write.cjs "$f" 2>/dev/null | grep -E '^WRITE-HARNESS (MATCH|DIFF|ALLOWED)')
  verdict=$(echo "$out" | grep -oE '^(WRITE-HARNESS) (MATCH|DIFF|ALLOWED)' | awk '{print $2}')
  if [ "$verdict" = "MATCH" ]; then pass=$((pass+1)); v=MATCH
  elif [ "$verdict" = "ALLOWED" ]; then pass=$((pass+1)); v=ALLOWED
  elif [ "$verdict" = "DIFF" ]; then diffc=$((diffc+1)); v=DIFF
  else errc=$((errc+1)); v=ERR
  fi
  rows+=("$base: $v")
  echo "$base: $v"
done
echo "TOTALS match=$pass diff=$diffc err=$errc"
