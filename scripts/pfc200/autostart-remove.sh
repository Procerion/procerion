#!/bin/sh
# Removes the Procerion autostart (init script, boot link, WBM hook); the runtime stays installed.
rm -f /etc/rc.d/S99_procerion /etc/config-tools/events/codesys/procerion /etc/init.d/procerion
# Names before v0.16.1.
rm -f /etc/rc.d/S99_procerion-runtime /etc/config-tools/events/codesys/procerion-runtime /etc/init.d/procerion-runtime
echo 'Autostart removed. Start the runtime with start.sh or start-background.sh.'
