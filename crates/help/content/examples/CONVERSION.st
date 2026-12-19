PROGRAM Main
VAR
(* @declare *)
    Raw : INT := 16383;
    Percent : REAL;
    Rounded : INT;
    Total : DINT;
    Flags : WORD;
(* @end *)
END_VAR
(* @insert *)
Percent := INT_TO_REAL(Raw) * 100.0 / 32767.0;
Rounded := REAL_TO_INT(Percent);
Total := INT_TO_DINT(Raw) * 1000;
Flags := INT_TO_WORD(Rounded);
(* @end *)
END_PROGRAM
