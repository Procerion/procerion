(* Test fixture: flags a link as alive while a heartbeat word keeps changing. *)
FUNCTION_BLOCK FB_LINK_WATCH
VAR_INPUT
    Heartbeat : DINT;
    CycleTimeS : REAL := 0.1;
    TimeoutS : REAL := 1.0;
END_VAR
VAR_OUTPUT
    Alive : BOOL := FALSE;
END_VAR
VAR
    Last : DINT := 0;
    QuietS : REAL := 0.0;
END_VAR
IF Heartbeat <> Last THEN
    Last := Heartbeat;
    QuietS := 0.0;
ELSE
    QuietS := QuietS + CycleTimeS;
END_IF;
Alive := QuietS < TimeoutS;
END_FUNCTION_BLOCK
