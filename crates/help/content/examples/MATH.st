(* @fields 3.0, 7 *)
PROGRAM Main
VAR
(* @declare *)
    A : REAL := 3.0;
    B : REAL := 4.0;
    Hypotenuse : REAL;
    Distance : REAL;
    Cube : REAL;
    Angle : REAL;
    Count : INT := 23;
    Remainder : INT;
(* @end *)
END_VAR
(* @insert *)
Hypotenuse := SQRT(A * A + B * B);
Distance := ABS(A - B);
Cube := EXPT(A, 3.0);
Angle := ATAN(B / A);
Remainder := Count MOD 7;
(* @end *)
END_PROGRAM
