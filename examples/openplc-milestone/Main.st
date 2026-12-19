PROGRAM ProcerionTest
VAR
    Expected : UINT := 1234;
    Counter : UDINT := 0;
    Pulse : BOOL := FALSE;
END_VAR

Counter := Counter + 1;
IF Counter >= 1000000 THEN
    Counter := 0;
END_IF;
Pulse := NOT Pulse;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
    TASK MainTask(INTERVAL := T#100ms, PRIORITY := 0);
    PROGRAM MainInstance WITH MainTask : ProcerionTest;
END_RESOURCE
END_CONFIGURATION
