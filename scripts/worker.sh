#!/bin/sh
set -eu

version=0.9.0
tools="${CARGO_TARGET_DIR:-target}/tools"
builder="$tools/bin/worker-build"

if [ ! -x "$builder" ] || [ "$("$builder" --version)" != "$version" ]; then
	echo "Installing worker-build $version"
	# Cache only the executable, not the build tool's intermediate files.
	(
		unset CARGO_TARGET_DIR
		CARGO_PROFILE_DEV_DEBUG=0 cargo install --locked -q worker-build --version "=$version" \
			--debug --bin worker-build --root "$tools"
	)
else
	echo "Using cached worker-build $version"
fi

"$builder" --release . --locked
# The Vite plugin loads .wasm imports as WebAssembly modules.
perl -pi -e 's/import source /import /' build/index.js
