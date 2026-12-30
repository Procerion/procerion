(* When the heat pump is not enough: counts how much too cold the water is, and for how long, and
   takes in one more step of the boiler for every StepSize. A short dip starts nothing. *)
FUNCTION_BLOCK FB_DegreeMinutes
VAR_INPUT
    Enable : BOOL;
    Setpoint : REAL;                (* [°C] *)
    T : REAL;                       (* [°C] *)
    Seconds : REAL;                 (* time gone since the last call *)
    StepSize : REAL := 120.0;       (* [K·min] *)
    MostSteps : INT := 3;
END_VAR
VAR_OUTPUT
    Deficit : REAL;                 (* 0 or below [K·min] *)
    Steps : INT;
END_VAR
IF NOT Enable THEN
    Deficit := 0.0;
    Steps := 0;
    RETURN;
END_IF;
IF T > Setpoint + 2.0 THEN
    (* Warm enough: the heat pump goes on alone, and the count starts again. *)
    Deficit := 0.0;
END_IF;
Deficit := LIMIT(-StepSize * (INT_TO_REAL(MostSteps) + 0.5), Deficit + (T - Setpoint) * Seconds / 60.0, 0.0);
IF Steps < MostSteps AND Deficit <= -StepSize * INT_TO_REAL(Steps + 1) THEN
    Steps := Steps + 1;
ELSIF Steps > 0 AND Deficit > -StepSize * (INT_TO_REAL(Steps) - 0.7) THEN
    Steps := Steps - 1;
END_IF;
Steps := LIMIT(0, Steps, MostSteps);
END_FUNCTION_BLOCK
