#!/bin/sh
# Procerion runtime on a WAGO PFC. It runs while the PLC runtime chosen in the web-based
# management is "none" (/etc/specific/rtsversion 0, WAGO's custom runtime), so it never shares
# the K-bus with CODESYS. Logins use the PFC's own users (control.system_users in runtime.json).
# Every step is written to the system log with the tag "procerion" (/var/log/messages).
DIR=@DIR@
log() { logger -t procerion "$*"; echo "$*"; }
version() { cat /etc/specific/rtsversion 2>/dev/null || echo unknown; }
selected() { [ "$(version)" = "0" ]; }
# The runtime's own executable, not just a process of that name (a script's process gets the
# script's file name). "(deleted)" after an update replaced it while running.
running() {
    for p in $(pidof procerion-runtime); do
        case "$(readlink /proc/$p/exe 2>/dev/null)" in "$DIR/procerion-runtime"*) return 0 ;; esac
    done
    return 1
}
start() {
    running && { log "runtime already running (pid $(pidof procerion-runtime))"; return 0; }
    cd "$DIR" || { log "cannot start: $DIR is missing"; return 1; }
    # CODESYS lets go of the K-bus when it has ended.
    i=0
    while { pidof codesys3 >/dev/null || pidof plclinux_rt >/dev/null; } && [ $i -lt 30 ]; do sleep 1; i=$((i + 1)); done
    if pidof codesys3 >/dev/null || pidof plclinux_rt >/dev/null; then
        log "cannot start: CODESYS is still running after 30 s"
        return 1
    fi
    [ -f runtime.log ] && mv -f runtime.log runtime.log.1
    # setsid: the runtime leaves the session of whoever started it (the web-based management,
    # an SSH login), so it is not ended with it.
    detach=; command -v setsid >/dev/null 2>&1 && detach=setsid
    (unset PROCERION_RUNTIME_USER PROCERION_RUNTIME_PASSWORD
     exec $detach nohup ./procerion-runtime --config runtime.json > runtime.log 2>&1 < /dev/null) &
    sleep 2
    if running; then
        log "runtime started (pid $(pidof procerion-runtime)), PLC runtime 'none' in WBM"
    else
        log "runtime did not start; last lines of $DIR/runtime.log:"
        tail -n 5 runtime.log | while IFS= read -r line; do log "  $line"; done
        return 1
    fi
}
stop() {
    running || return 0
    sh "$DIR/stop.sh" >/dev/null 2>&1
    log "runtime stopped (PLC runtime in WBM: $(version))"
}
status() {
    echo "PLC runtime in WBM: $(version) (0 = none = Procerion)"
    echo "RUN/STOP switch: $(/etc/config-tools/get_run_stop_switch_value 2>/dev/null || echo unknown)"
    if running; then echo "procerion-runtime: running (pid $(pidof procerion-runtime))"; else echo "procerion-runtime: not running"; fi
    [ -f "$DIR/runtime.log" ] && { echo "--- $DIR/runtime.log"; tail -n 15 "$DIR/runtime.log"; }
}
# One at a time: the hook can run twice during one change in WBM.
LOCK=/tmp/procerion-init.lock
i=0
while ! mkdir "$LOCK" 2>/dev/null && [ $i -lt 60 ]; do sleep 1; i=$((i + 1)); done
trap 'rmdir "$LOCK" 2>/dev/null' EXIT
case "$1" in
    start) if selected; then start; else log "PLC runtime in WBM is $(version), not 'none': Procerion stays stopped"; fi ;;
    stop) stop ;;
    restart) stop; selected && start ;;
    # From WAGO's events/codesys hook: run exactly when "none" is chosen.
    follow) log "PLC runtime changed in WBM: $(version)"; if selected; then start; else stop; fi ;;
    status) status ;;
    *) echo "Usage: $0 start|stop|restart|follow|status"; exit 1 ;;
esac
exit 0
