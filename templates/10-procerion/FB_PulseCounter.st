FUNCTION_BLOCK FB_PulseCounter
VAR_INPUT
    Pulse : BOOL;
    Reset : BOOL;
END_VAR
VAR_OUTPUT
    Count : INT;
END_VAR
VAR
    Previous : BOOL;
END_VAR
IF Reset THEN
    Count := 0;
ELSIF Pulse AND NOT Previous AND Count < 32767 THEN
    Count := Count + 1;
END_IF;
Previous := Pulse;
END_FUNCTION_BLOCK
