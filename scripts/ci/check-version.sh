#!/usr/bin/env bash
set -euo pipefail

version=$(jq -er .version package.json)
number='(0|[1-9][0-9]*)'
if [[ ! "$version" =~ ^$number\.$number\.$number$ ]]; then
  echo 'Expected a stable X.Y.Z version in package.json.' >&2
  exit 1
fi

if [[ $# -gt 0 && "$1" != "v$version" ]]; then
  echo 'The release tag must match the package version.' >&2
  exit 1
fi

jq -e --arg v "$version" '.version == $v and .packages[""].version == $v' package-lock.json >/dev/null
jq -e --arg v "$version" '.version == $v' src-tauri/tauri.conf.json >/dev/null
for manifest in crates/trace/Cargo.toml src-tauri/Cargo.toml; do
  cargo metadata --format-version 1 --no-deps --locked --manifest-path "$manifest" |
    jq -e --arg v "$version" '.packages | length > 0 and all(.version == $v)' >/dev/null
done
