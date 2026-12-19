FUNCTION_BLOCK FB_HeatingDemand
VAR_INPUT
    Enable : BOOL;
    Temperature : REAL;
    Setpoint : REAL;
    Deadband : REAL := 1.0;
END_VAR
VAR_OUTPUT
    Demand : BOOL;
END_VAR
IF NOT Enable THEN
    Demand := FALSE;
ELSIF Temperature < Setpoint - ABS(Deadband) THEN
    Demand := TRUE;
ELSIF Temperature >= Setpoint THEN
    Demand := FALSE;
END_IF;
END_FUNCTION_BLOCK
