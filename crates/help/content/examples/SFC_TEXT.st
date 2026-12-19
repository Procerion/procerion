PROGRAM Main
VAR
(* @declare *)
    Start : BOOL := TRUE;
    Filled : INT;
    Pump, Full : BOOL;
(* @end *)
END_VAR
(* @insert *)
INITIAL_STEP Idle : END_STEP
STEP Filling : Pump(N); Count(N); END_STEP
STEP Done : Full(S); END_STEP
TRANSITION FROM Idle TO Filling := Start; END_TRANSITION
TRANSITION FROM Filling TO Done := Filled >= 3; END_TRANSITION
ACTION Count :
    IF Count.Q THEN
        Filled := Filled + 1;
    END_IF;
END_ACTION
(* @end *)
END_PROGRAM
