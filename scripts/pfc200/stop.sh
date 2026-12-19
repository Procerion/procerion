#!/bin/sh
# Stops the runtime; the KNX gateway ends with it.
pid=$(pidof procerion-runtime) || { echo 'procerion-runtime is not running.'; exit 0; }
kill $pid
i=0
while pidof procerion-runtime >/dev/null && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
if pidof procerion-runtime >/dev/null; then kill -9 $(pidof procerion-runtime); fi
pidof procerion-knx-gateway >/dev/null && kill $(pidof procerion-knx-gateway)
pidof procerion-hmi-gateway >/dev/null && kill $(pidof procerion-hmi-gateway)
pidof procerion-opcua >/dev/null && kill $(pidof procerion-opcua)
echo 'procerion-runtime is stopped.'
