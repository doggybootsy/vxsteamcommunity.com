#!/bin/sh
set -eu
. ./scripts/timing.sh

start_timer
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
	report_time "Installing worker-build $version"
else
	report_time "Checking cached worker-build $version"
fi

start_timer
bun --no-env-file scripts/compile.js "$builder" "$@"
# The Vite plugin loads .wasm imports as WebAssembly modules.
perl -pi -e 's/import source /import /' build/index.js
report_time "Worker build including bindings"
