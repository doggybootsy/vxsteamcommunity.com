#!/bin/sh
set -eu

# Workers Builds runs the build and deploy commands in separate shells.
# Reuse this checkout's packaged Worker even though Cargo's environment is gone.
if [ "${WORKERS_CI:-}" = 1 ]; then
	if [ ! -f .cloudflare/output/v1/workers/default/worker.config.json ]; then
		echo "Missing Worker package. Set the Workers Builds build command to 'bun run build:ci'." >&2
		exit 1
	fi
	exec cf deploy --prebuilt "$@"
fi

bun run worker
exec cf deploy "$@"
