PROGRAM Main
VAR
    Run : BOOL := FALSE;
    Reverse : BOOL := FALSE;
    RequestedSteps : INT := 8;
    Sequence : FB_LAB_STEPPER_PULSES;
    TestStep, TestDirection, TestActive, TestDone : BOOL;
    CommandedSteps : INT;
    SimPositionMm : REAL;
END_VAR

Sequence(Run := Run, Reverse := Reverse, Steps := RequestedSteps);
TestStep := Sequence.Step;
TestDirection := Sequence.Direction;
TestActive := Sequence.Busy;
TestDone := Sequence.Done;
CommandedSteps := Sequence.CommandedSteps;
IF Run THEN
    SimPositionMm := INT_TO_REAL(CommandedSteps);
    IF TestDirection THEN
        SimPositionMm := -SimPositionMm;
    END_IF;
END_IF;
END_PROGRAM
