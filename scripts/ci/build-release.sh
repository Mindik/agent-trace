#!/usr/bin/env bash
set -euo pipefail

target=$1
case "$target/$(uname -s)/$(uname -m)" in
  macos-arm64/Darwin/arm64) bundle=app ;;
  linux-amd64/Linux/x86_64|linux-arm64/Linux/aarch64) bundle=deb ;;
  *) echo 'The release target does not match the runner.' >&2; exit 1 ;;
esac

# rustc applies the last matching prefix. Put narrower paths after the home directory.
remaps=(
  "--remap-path-prefix=$HOME=home"
  "--remap-path-prefix=$RUNNER_TEMP=build"
  "--remap-path-prefix=$GITHUB_WORKSPACE=agent-trace"
  "--remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=rust"
  "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
)
CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f'; printf '%s' "${remaps[*]}")
export CARGO_ENCODED_RUSTFLAGS
export CARGO_PROFILE_RELEASE_STRIP=symbols

output="$RUNNER_TEMP/packages"
stage=$(mktemp -d "$RUNNER_TEMP/agenttrace.XXXXXX")
mkdir "$output" "$stage/cli"

# Gather the target's notices before the bundler copies resources into the app.
host=$(rustc -vV | awk '/^host: / {print $2}')
for manifest in src-tauri/Cargo.toml crates/trace/Cargo.toml; do
  cargo fetch --locked --target "$host" --manifest-path "$manifest"
done
node scripts/ci/rust-notices.mjs > "$stage/cli/RUST_NOTICES.txt"
test -s "$stage/cli/RUST_NOTICES.txt"
config=$(jq -nc --arg notices "$stage/cli/RUST_NOTICES.txt" \
  '{bundle: {resources: {($notices): "RUST_NOTICES.txt"}}}')
npm run tauri build -- --config "$config" --ci --bundles "$bundle" -- --locked
npm run build:launcher
git diff --exit-code --quiet -- package-lock.json src-tauri/Cargo.lock crates/trace/Cargo.lock

install -m 755 crates/trace/target/release/agent-trace-run "$stage/cli/agent-trace-run"
cp LICENSE docs/design/OCTICONS-LICENSE.txt THIRD_PARTY_NOTICES.md "$stage/cli/"

if [[ "$bundle" == app ]]; then
  app=src-tauri/target/release/bundle/macos/AgentTrace.app
  desktop="$app/Contents/MacOS/agent-trace"
  resources="$app/Contents/Resources"
  codesign --force --sign - "$app"
  codesign --force --sign - "$stage/cli/agent-trace-run"
  codesign --verify --deep --strict "$app"
  codesign --verify --strict "$stage/cli/agent-trace-run"
else
  packages=(src-tauri/target/release/bundle/deb/*.deb)
  test "${#packages[@]}" -eq 1
  deb="${packages[0]}"
  test "$(dpkg-deb -f "$deb" Architecture)" = "${target#linux-}"
  test "$(dpkg-deb -f "$deb" Version)" = "$(jq -r .version package.json)"
  dpkg-deb -x "$deb" "$stage/desktop"
  desktop="$stage/desktop/usr/bin/agent-trace"
  resources="$stage/desktop/usr/lib/$(jq -er .productName src-tauri/tauri.conf.json)"
fi

test -x "$desktop"
for notice in LICENSE OCTICONS-LICENSE.txt THIRD_PARTY_NOTICES.md RUST_NOTICES.txt; do
  cmp "$stage/cli/$notice" "$resources/$notice"
done
node scripts/audit-public.mjs --binary "$desktop" "$stage/cli/agent-trace-run" "$resources/RUST_NOTICES.txt"

if [[ "$bundle" == app ]]; then
  ditto -c -k --norsrc --keepParent "$app" "$output/AgentTrace-$target.zip"
  unzip -tq "$output/AgentTrace-$target.zip"
else
  cp "$deb" "$output/AgentTrace-$target.deb"
fi
COPYFILE_DISABLE=1 tar -czf "$output/agent-trace-run-$target.tar.gz" -C "$stage/cli" \
  agent-trace-run LICENSE OCTICONS-LICENSE.txt THIRD_PARTY_NOTICES.md RUST_NOTICES.txt
