#!/bin/sh
set -eu
. ./scripts/timing.sh

start_timer
bun run cf build "$@"
report_time "Cloudflare packaging"
