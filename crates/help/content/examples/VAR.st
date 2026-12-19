FUNCTION_BLOCK FB_Tank
VAR_INPUT
    Level : REAL;
END_VAR
VAR_OUTPUT
    High : BOOL;
    Low : BOOL;
END_VAR
VAR_IN_OUT
    Alarms : INT;
END_VAR
VAR
    WasHigh : BOOL;
END_VAR
VAR CONSTANT
    HighLimit : REAL := 90.0;
    LowLimit : REAL := 10.0;
END_VAR
High := Level >= HighLimit;
Low := Level <= LowLimit;
IF High AND NOT WasHigh THEN
    Alarms := Alarms + 1;
END_IF;
WasHigh := High;
END_FUNCTION_BLOCK
