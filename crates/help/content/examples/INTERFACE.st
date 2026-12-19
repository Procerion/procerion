INTERFACE I_Drive
METHOD Start : BOOL
END_METHOD
END_INTERFACE

FUNCTION_BLOCK FB_Pump IMPLEMENTS I_Drive
VAR_OUTPUT
    Running : BOOL;
END_VAR
METHOD PUBLIC Start : BOOL
Running := TRUE;
Start := Running;
END_METHOD
END_FUNCTION_BLOCK

FUNCTION_BLOCK FB_Fan IMPLEMENTS I_Drive
VAR_OUTPUT
    Speed : INT;
END_VAR
METHOD PUBLIC Start : BOOL
Speed := 100;
Start := TRUE;
END_METHOD
END_FUNCTION_BLOCK

PROGRAM Main
VAR
(* @declare *)
    Pump : FB_Pump;
    Fan : FB_Fan;
    Drives : ARRAY [1..2] OF I_Drive;
    Started : INT;
    AsPump : REF_TO FB_Pump;
    FirstIsPump, SecondIsPump : BOOL;
    I : INT;
(* @end *)
END_VAR
(* @insert *)
Drives[1] := Pump;
Drives[2] := Fan;
Started := 0;
FOR I := 1 TO 2 DO
    IF Drives[I].Start() THEN
        Started := Started + 1;
    END_IF;
END_FOR;
AsPump ?= Drives[1];
FirstIsPump := AsPump <> NULL;
AsPump ?= Drives[2];
SecondIsPump := AsPump <> NULL;
(* @end *)
END_PROGRAM
