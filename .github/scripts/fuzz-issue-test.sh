#!/usr/bin/env bash
# Test of fuzz-issue.sh against a real crash: runs the planted_panic fuzz target until it panics,
# then files the crash in dry-run mode with a fake `gh` that can only list issues.
#
# Usage, from the repository root: .github/scripts/fuzz-issue-test.sh
# Needs cargo-fuzz and the nightly toolchain pinned in fuzz/rust-toolchain.toml.
#
# Checks that
#   - with no open issue for the crash hash, the script prints a `gh issue create` command whose
#     title names the target and the panic location;
#   - with an open issue for that hash, it files nothing.
set -euo pipefail

root=$(pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/crash" "$tmp/corpus"

cat > "$tmp/bin/gh" <<'FAKE'
#!/usr/bin/env bash
if [ "$1 $2" = "issue list" ]; then
  echo "$*" >> "$FAKE_GH_CALLS"
  echo "$FAKE_OPEN_ISSUES"
  exit 0
fi
echo "fake gh: refusing '$*'" >&2
exit 99
FAKE
chmod +x "$tmp/bin/gh"

fail() { echo "FAIL: $*" >&2; exit 1; }

# The toolchain's host, not cargo-fuzz's own default: a musl build of cargo-fuzz defaults to musl.
host=$(cd fuzz && rustc -vV | sed -n 's/^host: //p')
if (cd fuzz && cargo fuzz run --target "$host" --features planted-panic planted_panic \
  "$tmp/corpus" -- -max_total_time=120 -artifact_prefix="$tmp/crash/") \
  > "$tmp/crash/fuzz.log" 2>&1; then
  fail "planted_panic ran without crashing"
fi
grep -q '^==[0-9]*== ERROR: libFuzzer' "$tmp/crash/fuzz.log" || {
  cat "$tmp/crash/fuzz.log" >&2
  fail "planted_panic did not run to a libFuzzer crash"
}

file_issue() {
  PATH="$tmp/bin:$PATH" GH_REPO=owner/repo RUN_URL=https://example.invalid/run DRY_RUN=1 \
    FAKE_GH_CALLS="$tmp/calls" FAKE_OPEN_ISSUES=$1 \
    "$root/.github/scripts/fuzz-issue.sh" planted_panic "$tmp/crash"
}

out=$(file_issue 0)
echo "$out"
grep -q '^gh issue create --repo owner/repo --title ' <<< "$out" || fail "no create command"
grep -q 'fuzz\\(planted_panic\\):\\ fuzz_targets/planted_panic.rs:[0-9]*:[0-9]*' <<< "$out" \
  || fail "title lacks the target or panic location"
hash=$(sed -n 's/.*\\\[\([0-9a-f]\{12\}\)\\\].*/\1/p' <<< "$out")
[ -n "$hash" ] || fail "title lacks the crash hash"
grep -q "\"$hash\" in:title" "$tmp/calls" || fail "dedupe query does not search the hash"

out=$(file_issue 1)
echo "$out"
grep -q "already tracks $hash; not filing" <<< "$out" || fail "duplicate was not skipped"
! grep -q 'gh issue create' <<< "$out" || fail "duplicate was filed"

echo "fuzz-issue-test: ok"
