# Source from repository root. Limit caches and tools to this checkout.
export CARGO_HOME="$PWD/.local/cargo"
export RUSTUP_HOME="$PWD/.local/rustup"
export npm_config_cache="$PWD/.local/npm"
export PATH="$CARGO_HOME/bin:$PATH"
