(* @fields T#3S *)
PROGRAM Main
VAR
(* @declare *)
    Button : BOOL;
    Bell : BOOL;
    Pulse : TP;
(* @end *)
END_VAR
(* @insert *)
Pulse(IN := Button, PT := T#3S);
Bell := Pulse.Q;
(* @end *)
END_PROGRAM
