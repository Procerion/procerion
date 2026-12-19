(* @fields T#2M *)
PROGRAM Main
VAR
(* @declare *)
    Motion : BOOL;
    Light : BOOL;
    OffDelay : TOF;
(* @end *)
END_VAR
(* @insert *)
OffDelay(IN := Motion, PT := T#2M);
Light := OffDelay.Q;
(* @end *)
END_PROGRAM
