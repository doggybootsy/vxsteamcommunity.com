# Perl already handles the Worker import rewrite. Use the same clock on macOS
# and Linux so a warm build shorter than a second still has a useful duration.
start_timer() {
	phase_start=$(perl -MTime::HiRes=time -e 'print time()')
}

report_time() {
	duration=$(perl -MTime::HiRes=time -e 'printf "%.2fs", time() - shift' "$phase_start")
	echo "$1 took $duration"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "- $1 took **$duration**" >> "$GITHUB_STEP_SUMMARY"
	fi
}
