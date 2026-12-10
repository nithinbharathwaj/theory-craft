#!/usr/bin/env bash
# Files one issue for a fuzz crash, unless an open issue already has the same crash hash.
#
# Usage: fuzz-issue.sh <target> <dir>
#   <dir> holds fuzz.log (the cargo fuzz output) and the input libFuzzer wrote.
# Env: GH_REPO (owner/name), RUN_URL (the run that keeps the input as an artifact),
#      DRY_RUN=1 to print the `gh issue create` command and body instead of running it.
#
# The crash hash covers the target and the crash signature: the panic location, or else the kind
# libFuzzer or the sanitizer reports. Different inputs for the same bug share one issue.
set -euo pipefail

target=$1
dir=$2
log=$dir/fuzz.log

input=$(sed -n 's/.*Test unit written to \(.*\)$/\1/p' "$log" | tail -n 1)
[ -n "$input" ] || { echo "fuzz-issue: no crash input recorded in $log" >&2; exit 1; }
input=$dir/$(basename "$input")
[ -f "$input" ] || { echo "fuzz-issue: $input is missing" >&2; exit 1; }

signature=$(sed -n 's/.* panicked at \(.*\):$/\1/p' "$log" | head -n 1)
if [ -z "$signature" ]; then
  signature=$(sed -n 's/.*ERROR: \([A-Za-z]*\): \([a-z-]*\).*/\1 \2/p' "$log" | head -n 1)
fi
signature=${signature:-unknown crash}
hash=$(printf '%s\n%s\n' "$target" "$signature" | sha256sum | cut -c 1-12)
title="fuzz($target): $signature [$hash]"

open=$(gh issue list --repo "$GH_REPO" --state open --search "\"$hash\" in:title" \
  --json number --jq length)
if [ "$open" -gt 0 ]; then
  echo "fuzz-issue: an open issue already tracks $hash; not filing"
  exit 0
fi

body=$(mktemp)
trap 'rm -f "$body"' EXIT
{
  echo "The nightly \`fuzz\` workflow found a crash in \`$target\`."
  echo
  echo "- Signature: \`$signature\`"
  echo "- Crash hash: \`$hash\`"
  echo "- Input: \`$(basename "$input")\`, $(wc -c < "$input") bytes, in the artifact of $RUN_URL"
  echo
  echo "Reproduce from \`fuzz/\` with \`cargo fuzz run $target <input>\`."
} > "$body"

cmd=(gh issue create --repo "$GH_REPO" --title "$title" --body-file "$body")
if [ "${DRY_RUN:-0}" = 1 ]; then
  echo "fuzz-issue: dry run:"
  printf '%q ' "${cmd[@]}"
  echo
  cat "$body"
else
  "${cmd[@]}"
fi
