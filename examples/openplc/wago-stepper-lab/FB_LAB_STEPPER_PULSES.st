(* Slow bench pulses for an indicator or simulator. Counts commanded edges.
   Call once per scan. Run must be seen low before a sequence can start. *)
FUNCTION_BLOCK FB_LAB_STEPPER_PULSES
VAR_INPUT
    Run : BOOL := FALSE;
    Reverse : BOOL := FALSE;
    Steps : INT := 8;
END_VAR
VAR_OUTPUT
    Step : BOOL := FALSE;
    Direction : BOOL := FALSE;
    Busy : BOOL := FALSE;
    Done : BOOL := FALSE;
    Aborted : BOOL := FALSE;
    InvalidSteps : BOOL := FALSE;
    CommandedSteps : INT := 0;
END_VAR
VAR
    Armed : BOOL := FALSE;
    Target : INT;
    ResetTimer : BOOL := FALSE;
    PhaseTimer : TON;
END_VAR

PhaseTimer(IN := Busy AND Run AND NOT ResetTimer, PT := T#1s);
ResetTimer := FALSE;

IF NOT Run THEN
    IF Busy THEN
        Aborted := TRUE;
    END_IF;
    Armed := TRUE;
    Busy := FALSE;
    Step := FALSE;
    Direction := FALSE;
ELSIF Armed THEN
    Armed := FALSE;
    CommandedSteps := 0;
    Done := FALSE;
    Aborted := FALSE;
    InvalidSteps := (Steps < 1) OR (Steps > 32);
    Busy := NOT InvalidSteps;
    IF Busy THEN
        Target := Steps;
        Direction := Reverse;
    END_IF;
ELSIF Busy AND PhaseTimer.Q THEN
    ResetTimer := TRUE;
    IF Step THEN
        Step := FALSE;
        IF CommandedSteps = Target THEN
            Busy := FALSE;
            Done := TRUE;
        END_IF;
    ELSE
        Step := TRUE;
        CommandedSteps := CommandedSteps + 1;
    END_IF;
END_IF;
END_FUNCTION_BLOCK
