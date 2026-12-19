PROGRAM Main
VAR
(* @declare *)
    Start : BOOL;
    Stop : BOOL;
    Motor : BOOL;
    Latch : SR;
(* @end *)
END_VAR
(* @insert *)
Latch(S1 := Start, R := Stop);
Motor := Latch.Q1;
(* @end *)
END_PROGRAM
