(* Lets the fans work no harder than the zone that needs most: the duct pressure goes down until the
   most open damper is between 80 and 90 %. *)
FUNCTION_BLOCK FB_PressureReset
VAR_INPUT
    Enable : BOOL;                  (* FALSE: holds StartPressure *)
    MostOpen : REAL;                (* the most open damper [%] *)
    Lowest : REAL := 50.0;          (* [Pa] *)
    Highest : REAL := 200.0;        (* [Pa] *)
    StartPressure : REAL := 100.0;  (* [Pa] *)
    Rate : REAL := 3.0;             (* the fastest change [Pa/s] *)
    CycleTime : TIME := T#100ms;
END_VAR
VAR_OUTPUT
    Setpoint : REAL := 100.0;       (* [Pa] *)
END_VAR
VAR
    Pull : REAL;
END_VAR
IF NOT Enable THEN
    Setpoint := LIMIT(Lowest, StartPressure, Highest);
    RETURN;
END_IF;
IF MostOpen > 90.0 THEN
    Pull := (MostOpen - 90.0) / 5.0;
ELSIF MostOpen < 80.0 THEN
    Pull := (MostOpen - 80.0) / 20.0;
ELSE
    Pull := 0.0;
END_IF;
Setpoint := LIMIT(Lowest, Setpoint + LIMIT(-1.0, Pull, 1.0) * Rate * TIME_TO_REAL(CycleTime) / 1000.0, Highest);
END_FUNCTION_BLOCK
