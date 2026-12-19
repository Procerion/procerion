FUNCTION_BLOCK COUNTER
VAR_INPUT
    Pulse  : BOOL;
    Reset  : BOOL;
    Enable : BOOL;
END_VAR
VAR_OUTPUT
    Count : INT := 0;
END_VAR
VAR
    PreviousPulse : BOOL := FALSE;
END_VAR

IF Reset THEN
    Count := 0;
ELSIF Enable AND Pulse AND NOT PreviousPulse THEN
    IF Count < 32767 THEN
        Count := Count + 1;
    END_IF;
END_IF;

PreviousPulse := Pulse;
END_FUNCTION_BLOCK