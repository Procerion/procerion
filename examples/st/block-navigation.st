(* Editor navigation example: no physical I/O. *)
FUNCTION_BLOCK Drive
VAR_INPUT
    Enable : BOOL;
END_VAR
VAR_OUTPUT
    Ready : BOOL;
END_VAR
Ready := Enable;
END_FUNCTION_BLOCK

PROGRAM NavigationDemo
VAR
    Motor : Drive;
    Other : Drive;
    Lamp : BOOL;
    Spare : BOOL;
END_VAR
Motor(Enable := TRUE);
Other(Enable := FALSE);
Lamp := Motor.Ready;
Spare := Other.Ready;
Lamp := Lamp AND Motor.Ready;
END_PROGRAM
