(* Shared between the fast measurement and the slow supervision. Each variable has one writer. *)
VAR_GLOBAL
    Plant : ST_Plant;               (* the demo sequence or the HMI *)
    Power : ST_Power;               (* Measurement *)
    CapacitorSteps : INT;           (* Supervision: steps of 12.5 kvar connected *)
    EventActive : BOOL;             (* Measurement: the voltage is outside its limits now *)
    EventKind : INT;                (* 0 none, 1 dip, 2 swell, 3 interruption *)
    EventLevel : REAL := 100.0;     (* the worst voltage of the event [%] *)
    EventsDone : UDINT;             (* counts up when an event is over *)
    LastKind : INT;                 (* the event that ended last *)
    LastLevel : REAL;               (* [%] *)
    LastDuration : TIME;
END_VAR
