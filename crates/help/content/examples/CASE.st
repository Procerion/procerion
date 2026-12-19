PROGRAM Main
VAR
(* @declare *)
    Step : INT := 0;
    Start : BOOL;
    Valve : BOOL;
    Pump : BOOL;
(* @end *)
END_VAR
(* @insert *)
CASE Step OF
    0:
        Valve := FALSE;
        Pump := FALSE;
        IF Start THEN
            Step := 10;
        END_IF;
    10:
        Valve := TRUE;
        Step := 20;
    20:
        Pump := TRUE;
        IF NOT Start THEN
            Step := 0;
        END_IF;
ELSE
    Step := 0;
END_CASE;
(* @end *)
END_PROGRAM
