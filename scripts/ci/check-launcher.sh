#!/usr/bin/env bash
set -euo pipefail

# Run the exact release binary on the target OS without a real CLI or profile.
launcher=$1
testdir=$(mktemp -d "$RUNNER_TEMP/launcher.XXXXXX")
parent=00000000-0000-4000-8000-000000000001
child=00000000-0000-4000-8000-000000000002
printf '{"type":"thread.started","thread_id":"%s"}\n' "$child" > "$testdir/expected"
cat > "$testdir/codex2" <<'STUB'
#!/bin/sh
set -eu
test "$1" = exec
test "$2" = --json
printf '{"type":"thread.started","thread_id":"%s"}\n' "$CHILD"
printf 'fixture\n' >&2
STUB
chmod 700 "$testdir/codex2"

env -i PATH="$testdir" CODEX_THREAD_ID="$parent" CHILD="$child" AGENT_TRACE_LINK_DIR="$testdir/links" \
  "$launcher" exec --json > "$testdir/stdout" 2> "$testdir/stderr"
cmp "$testdir/expected" "$testdir/stdout"
test "$(cat "$testdir/stderr")" = fixture
jq -e --arg parent "$parent" --arg child "$child" \
  'keys == ["child_id", "parent_id", "started_ms"] and .parent_id == $parent and .child_id == $child and .started_ms > 0' \
  "$testdir/links/$parent-$child.json" >/dev/null
