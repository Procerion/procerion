(* @fields 19.0, 24.0 *)
PROGRAM Main
VAR
(* @declare *)
    Temperature : REAL := 18.0;
    Heating : BOOL;
    Cooling : BOOL;
(* @end *)
END_VAR
(* @insert *)
IF Temperature < 19.0 THEN
    Heating := TRUE;
    Cooling := FALSE;
ELSIF Temperature > 24.0 THEN
    Heating := FALSE;
    Cooling := TRUE;
ELSE
    Heating := FALSE;
    Cooling := FALSE;
END_IF;
(* @end *)
END_PROGRAM
