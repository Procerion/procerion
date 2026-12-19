(* @fields 80.0, 6.0 *)
PROGRAM Main
VAR
(* @declare *)
    Temperature : REAL := 85.0;
    Pressure : REAL := 4.0;
    Bypass : BOOL;
    Alarm : BOOL;
    Acknowledged : BOOL;
    Flashing : BOOL;
    Mode : INT := 2;
    LastMode : INT;
    Changed : BOOL;
(* @end *)
END_VAR
(* @insert *)
Alarm := Temperature > 80.0 OR (Pressure >= 6.0 AND NOT Bypass);
Flashing := Alarm XOR Acknowledged;
Changed := Mode <> LastMode;
LastMode := Mode;
(* @end *)
END_PROGRAM
