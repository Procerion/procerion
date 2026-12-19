(* Offline task-order example. No located variables or physical I/O. *)
VAR_GLOBAL
    Sequence : DINT := 0;
END_VAR

PROGRAM CycleReset
VAR
    Runs : DINT := 0;
END_VAR
Sequence := 0;
Runs := Runs + 1;
END_PROGRAM

PROGRAM AppendOne
VAR
    Runs : DINT := 0;
    Observed : DINT := 0;
END_VAR
Sequence := Sequence * 10 + 1;
Observed := Sequence;
Runs := Runs + 1;
END_PROGRAM

PROGRAM AppendTwo
VAR
    Runs : DINT := 0;
    Observed : DINT := 0;
END_VAR
Sequence := Sequence * 10 + 2;
Observed := Sequence;
Runs := Runs + 1;
END_PROGRAM

CONFIGURATION Config0
RESOURCE Res0 ON PLC
TASK MainTask(INTERVAL := T#100ms, PRIORITY := 0);
PROGRAM ResetCycle WITH MainTask : CycleReset;
PROGRAM First WITH MainTask : AppendOne;
PROGRAM Middle WITH MainTask : AppendTwo;
PROGRAM Last WITH MainTask : AppendOne;
END_RESOURCE
END_CONFIGURATION
