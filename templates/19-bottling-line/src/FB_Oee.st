(* Overall equipment effectiveness: how much of the planned time became good bottles. *)
FUNCTION_BLOCK FB_Oee
VAR_INPUT
    Reset : BOOL;
    Seconds : REAL;                 (* since the last call *)
    Planned : BOOL;                 (* the line should run now *)
    Runs : BOOL;                    (* and does *)
    Total : UDINT;                  (* bottles so far *)
    Good : UDINT;
    BestSeconds : REAL;             (* for one bottle, at the best rate *)
END_VAR
VAR_OUTPUT
    Availability : REAL;            (* [%] *)
    Performance : REAL;             (* [%] *)
    Quality : REAL;                 (* [%] *)
    OEE : REAL;                     (* [%] *)
    PlannedTime : LREAL;            (* [s] *)
    RunTime : LREAL;                (* [s] *)
END_VAR
VAR
    BestTime : LREAL;               (* for the bottles so far, at the best rate [s] *)
    Counted : UDINT;
END_VAR
IF Reset THEN
    PlannedTime := 0.0;
    RunTime := 0.0;
    BestTime := 0.0;
    Counted := Total;
END_IF;
IF Planned THEN
    PlannedTime := PlannedTime + Seconds;
    IF Runs THEN
        RunTime := RunTime + Seconds;
    END_IF;
END_IF;
IF Total > Counted THEN
    BestTime := BestTime + UDINT_TO_LREAL(Total - Counted) * BestSeconds;
END_IF;
Counted := Total;
Availability := 0.0;
Performance := 0.0;
Quality := 0.0;
IF PlannedTime > 0.0 THEN
    Availability := LREAL_TO_REAL(100.0 * RunTime / PlannedTime);
END_IF;
IF RunTime > 0.0 THEN
    Performance := LREAL_TO_REAL(100.0 * BestTime / RunTime);
END_IF;
IF Total > 0 THEN
    Quality := LREAL_TO_REAL(100.0 * UDINT_TO_LREAL(Good) / UDINT_TO_LREAL(Total));
END_IF;
OEE := Availability * Performance * Quality / 10000.0;
END_FUNCTION_BLOCK
