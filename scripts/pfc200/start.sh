#!/bin/sh
# Starts the runtime in this terminal; the password is read here and passed in its environment.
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
echo "The runtime starts. Connect from Studio as $user. Stop with Ctrl+C."
PROCERION_RUNTIME_USER=$user PROCERION_RUNTIME_PASSWORD=$password exec ./procerion-runtime --config runtime.json
