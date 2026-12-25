#!/bin/sh
set -eu

export PATH="$HOME/.cargo/bin:$PATH"
if command -v rustup >/dev/null 2>&1; then
	rustup target add wasm32-unknown-unknown
else
	curl -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --target wasm32-unknown-unknown
fi

# Workers Builds restores Bun's cache between builds, but skips the repo's target/.
cache="$(bun pm cache)/vxsteamcommunity-rust"
export CARGO_TARGET_DIR="$cache/target"
export XDG_CACHE_HOME="$cache/tools"
exec bun run build
