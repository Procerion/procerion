PROGRAM Main
VAR
(* @declare *)
    Start : BOOL;
    Stop : BOOL;
    Motor : BOOL;
    Latch : RS;
(* @end *)
END_VAR
(* @insert *)
Latch(S := Start, R1 := Stop);
Motor := Latch.Q1;
(* @end *)
END_PROGRAM
