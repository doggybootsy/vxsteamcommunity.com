#!/bin/sh
set -eu
. ./scripts/timing.sh

start_timer
# Workers Builds restores Bun's cache. Keep the registry, compiled crates and
# worker-build tools together there, separate from the user's Cargo home.
cache="$(bun pm cache)/vxsteamcommunity-rust"
export CARGO_HOME="$cache/cargo"
export CARGO_TARGET_DIR="$cache/target"
export XDG_CACHE_HOME="$cache/tools"

export PATH="$HOME/.cargo/bin:$PATH"
if command -v rustup >/dev/null 2>&1; then
	rustup target add wasm32-unknown-unknown
else
	# On build images without Rust, reuse the minimal toolchain across jobs.
	export RUSTUP_HOME="$cache/rustup"
	export PATH="$CARGO_HOME/bin:$PATH"
	if [ ! -x "$CARGO_HOME/bin/rustup" ]; then
		curl -fsS https://sh.rustup.rs | sh -s -- -y --no-modify-path --default-toolchain none
	fi
	rustup toolchain install stable --profile minimal --target wasm32-unknown-unknown --default --no-self-update
fi

rustc --version
report_time "Rust toolchain setup"
exec bun run build
