(* @fields T#5S *)
PROGRAM Main
VAR
(* @declare *)
    Start : BOOL;
    Lamp : BOOL;
    OnDelay : TON;
(* @end *)
END_VAR
(* @insert *)
OnDelay(IN := Start, PT := T#5S);
Lamp := OnDelay.Q;
(* @end *)
END_PROGRAM
