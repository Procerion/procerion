(* Compares sampled bench readback against the completed command sequence.
   A matching count does not establish fieldbus health or mechanical motion. *)
FUNCTION_BLOCK FB_LAB_STEP_READBACK
VAR_INPUT
    Busy : BOOL;
    Done : BOOL;
    Aborted : BOOL;
    Readback : BOOL;
    Commanded : INT;
END_VAR
VAR_OUTPUT
    Observed : INT := 0;
    Checked : BOOL := FALSE;
    Mismatch : BOOL := FALSE;
END_VAR
VAR
    StartEdge : R_TRIG;
    ReadbackEdge : R_TRIG;
    Settle : TON;
    Observing : BOOL := FALSE;
    SeenLow : BOOL := FALSE;
END_VAR

StartEdge(CLK := Busy);
ReadbackEdge(CLK := Readback);
Settle(IN := Observing AND Done AND NOT Aborted, PT := T#1s);

IF StartEdge.Q THEN
    Observed := 0;
    Checked := FALSE;
    Mismatch := FALSE;
    Observing := TRUE;
    SeenLow := NOT Readback;
ELSIF Observing THEN
    IF Aborted THEN
        Observing := FALSE;
    ELSE
        SeenLow := SeenLow OR NOT Readback;
        IF SeenLow AND ReadbackEdge.Q AND (Observed < 32767) THEN
            Observed := Observed + 1;
        END_IF;
        IF Settle.Q THEN
            Checked := TRUE;
            Mismatch := NOT SeenLow OR Readback OR (Observed <> Commanded);
            Observing := FALSE;
        END_IF;
    END_IF;
END_IF;
END_FUNCTION_BLOCK
