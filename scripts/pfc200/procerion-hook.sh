#!/bin/sh
# Run by WAGO's config_runtime ("config") and /etc/init.d/runtime ("start", "stop") through
# run-parts when the PLC runtime is changed in the web-based management. In the background, so
# the web-based management does not wait while CODESYS ends.
[ "$1" = config ] || [ "$1" = start ] || [ "$1" = stop ] || exit 0
detach=; command -v setsid >/dev/null 2>&1 && detach=setsid
$detach /etc/init.d/procerion follow </dev/null >/dev/null 2>&1 &
exit 0
