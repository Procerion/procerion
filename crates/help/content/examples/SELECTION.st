(* @fields 5.0, 30.0 *)
PROGRAM Main
VAR
(* @declare *)
    Request : REAL := 35.0;
    Setpoint : REAL;
    T1 : REAL := 21.0;
    T2 : REAL := 23.5;
    Highest : REAL;
    Lowest : REAL;
    Boost : BOOL;
    Speed : REAL;
    Mode : INT := 1;
    Choice : INT;
(* @end *)
END_VAR
(* @insert *)
Setpoint := LIMIT(5.0, Request, 30.0);
Highest := MAX(T1, T2);
Lowest := MIN(T1, T2);
Speed := SEL(Boost, 50.0, 100.0);
Choice := MUX(Mode, 10, 20, 30);
(* @end *)
END_PROGRAM
