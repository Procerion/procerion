(* Dips, swells and interruptions as EN 50160 counts them: a dip when a phase goes below 90 % of the
   nominal voltage, a swell above 110 %, an interruption when all are below 5 %. The event is over
   when every phase is 2 % inside the limits again. *)
FUNCTION_BLOCK FB_VoltageEvents
VAR_INPUT
    U1 : REAL;                      (* RMS of the last period *)
    U2 : REAL;
    U3 : REAL;
    Nominal : REAL := 230.0;
    CycleTime : TIME := T#1ms;
    Ready : BOOL := TRUE;           (* FALSE while the RMS is not filled yet *)
END_VAR
VAR_OUTPUT
    Active : BOOL;
    Kind : INT;                     (* 0 none, 1 dip, 2 swell, 3 interruption *)
    Level : REAL := 100.0;          (* the worst so far [%] *)
    Finished : UDINT;               (* counts up when an event is over *)
    LastKind : INT;
    LastLevel : REAL;
    LastDuration : TIME;
END_VAR
VAR
    Lowest : REAL;
    Highest : REAL;
    Duration : TIME;
END_VAR
Lowest := 100.0 * MIN(MIN(U1, U2), U3) / Nominal;
Highest := 100.0 * MAX(MAX(U1, U2), U3) / Nominal;
IF NOT Ready THEN
    RETURN;
END_IF;
IF NOT Active THEN
    Kind := 0;
    Level := 100.0;
    IF Lowest < 90.0 THEN
        Kind := 1;
        Level := Lowest;
    ELSIF Highest > 110.0 THEN
        Kind := 2;
        Level := Highest;
    END_IF;
    Active := Kind > 0;
    Duration := T#0ms;
ELSE
    Duration := Duration + CycleTime;
    IF Kind = 2 THEN
        Level := MAX(Level, Highest);
    ELSE
        Level := MIN(Level, Lowest);
        IF Highest < 5.0 THEN Kind := 3; END_IF;
    END_IF;
    IF Lowest > 92.0 AND Highest < 108.0 THEN
        Active := FALSE;
        LastKind := Kind;
        LastLevel := Level;
        LastDuration := Duration;
        Finished := Finished + 1;
    END_IF;
END_IF;
END_FUNCTION_BLOCK
