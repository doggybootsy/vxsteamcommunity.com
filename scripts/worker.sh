#!/bin/sh
set -eu

version=0.9.0
builder=target/tools/bin/worker-build

if [ ! -x "$builder" ] || [ "$("$builder" --version)" != "$version" ]; then
	# Skip optimization and debug symbols for the build tool only.
	CARGO_PROFILE_DEV_DEBUG=0 cargo install -q worker-build --version "=$version" \
		--debug --bin worker-build --root target/tools
fi

"$builder" --release
perl -pi -e 's/import source /import /' build/index.js
