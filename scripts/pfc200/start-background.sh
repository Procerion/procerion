#!/bin/sh
# Starts the runtime in the background; it goes on after the SSH session ends. The password is
# read here and passed in the runtime's environment only. Output goes to runtime.log.
cd "$(dirname "$0")" || exit 1
if pidof procerion-runtime >/dev/null; then
    echo "procerion-runtime is already running (pid $(pidof procerion-runtime))."
    exit 1
fi
user=${PROCERION_RUNTIME_USER:-lab}
printf 'Choose a password for the user %s: ' "$user"
stty -echo
read -r password
stty echo
echo
[ -n "$password" ] || { echo 'Empty password.'; exit 1; }
[ -f runtime.log ] && mv -f runtime.log runtime.log.1
PROCERION_RUNTIME_USER=$user PROCERION_RUNTIME_PASSWORD=$password nohup ./procerion-runtime --config runtime.json > runtime.log 2>&1 < /dev/null &
unset password
sleep 2
if pidof procerion-runtime >/dev/null; then
    echo "The runtime runs in the background (pid $(pidof procerion-runtime)). Log: $(pwd)/runtime.log"
    head -n 5 runtime.log
else
    echo 'The runtime did not start:'
    cat runtime.log
    exit 1
fi
