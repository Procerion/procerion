PROGRAM Main
VAR
(* @declare *)
    Temperatures : ARRAY[1..4] OF REAL := [20.0, 21.5, 19.0, 22.0];
    Sum : REAL;
    Average : REAL;
    i : INT;
(* @end *)
END_VAR
(* @insert *)
Sum := 0.0;
FOR i := 1 TO 4 DO
    Sum := Sum + Temperatures[i];
END_FOR;
Average := Sum / 4.0;
(* @end *)
END_PROGRAM
