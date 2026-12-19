PROGRAM Stimulus
VAR_EXTERNAL
    Enable : BOOL;
    ResetCount : BOOL;
    Measured : INT;
    Phase : INT;
END_VAR
IF Phase >= 20 THEN
    Phase := 0;
END_IF;
Enable := TRUE;
ResetCount := FALSE;
Measured := 9;
CASE Phase OF
    0:
        Enable := FALSE;
        ResetCount := TRUE;
    1:
        Measured := 10;
    3:
        Measured := 10;
END_CASE;
Phase := Phase + 1;
END_PROGRAM
