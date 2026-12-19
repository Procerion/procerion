FUNCTION_BLOCK FB_Valve
VAR
    Opening : REAL;
END_VAR
METHOD PUBLIC Open : REAL
VAR_INPUT
    Percent : REAL;
END_VAR
THIS.Opening := LIMIT(0.0, Percent, 100.0);
Open := THIS.Opening;
END_METHOD
END_FUNCTION_BLOCK

FUNCTION_BLOCK FB_SlowValve EXTENDS FB_Valve
METHOD PUBLIC OVERRIDE Open : REAL
VAR_INPUT
    Percent : REAL;
END_VAR
Open := SUPER.Open(Percent := MIN(Percent, 80.0));
END_METHOD
END_FUNCTION_BLOCK

PROGRAM Main
VAR
(* @declare *)
    Normal : FB_Valve;
    Slow : FB_SlowValve;
    NormalOpening, SlowOpening : REAL;
(* @end *)
END_VAR
(* @insert *)
NormalOpening := Normal.Open(Percent := 120.0);
SlowOpening := Slow.Open(Percent := 95.0);
(* @end *)
END_PROGRAM
