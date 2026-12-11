#!/usr/bin/env bash
# Files one issue per new crash: runs fuzz-issue.sh on every `crash-<target>/` directory under $1,
# where the fuzz workflow's report job downloads them. Fails if any filing failed.
#
# Usage, from the repository root: .github/scripts/fuzz-report.sh <crashes directory>
set -u
shopt -s nullglob
status=0
for dir in "$1"/crash-*/; do
  target=$(basename "$dir")
  .github/scripts/fuzz-issue.sh "${target#crash-}" "$dir" || status=1
done
exit "$status"
