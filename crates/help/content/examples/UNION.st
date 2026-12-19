TYPE U_Register : UNION
    Value : REAL;
    Words : ARRAY [0..1] OF WORD;
END_UNION; END_TYPE

PROGRAM Main
VAR
(* @declare *)
    Register : U_Register;
    LowWord : WORD := 16#0000;
    HighWord : WORD := 16#41A4;
    Temperature : REAL;
    Upper : WORD;
(* @end *)
END_VAR
(* @insert *)
Register.Words[0] := LowWord;
Register.Words[1] := HighWord;
Temperature := Register.Value;   (* 20.5 *)
Register.Value := 1.0;
Upper := Register.Words[1];      (* 16#3F80 *)
(* @end *)
END_PROGRAM
