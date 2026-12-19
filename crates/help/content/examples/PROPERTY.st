FUNCTION_BLOCK FB_Tank
VAR
    LevelMm : REAL;
END_VAR
PROPERTY PUBLIC Percent : REAL
GET
Percent := LevelMm / 20.0;
END_GET
SET
LevelMm := Percent * 20.0;
END_SET
END_PROPERTY
PROPERTY PUBLIC Full : BOOL
GET
Full := LevelMm >= 1900.0;
END_GET
END_PROPERTY
END_FUNCTION_BLOCK

PROGRAM Main
VAR
(* @declare *)
    Tank : FB_Tank;
    Shown : REAL;
    Alarm : BOOL;
(* @end *)
END_VAR
(* @insert *)
Tank.Percent := 96.0;
Shown := Tank.Percent;
Alarm := Tank.Full;
(* @end *)
END_PROGRAM
