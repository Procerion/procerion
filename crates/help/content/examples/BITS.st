(* @fields 2, 8, 1, 16#00F0 *)
PROGRAM Main
VAR
(* @declare *)
    Status : WORD := 16#0003;
    Shifted : WORD;
    HighByte : BYTE;
    Pattern : BYTE := 16#81;
    Rotated : BYTE;
    Masked : WORD;
(* @end *)
END_VAR
(* @insert *)
Shifted := SHL(Status, 2);
HighByte := WORD_TO_BYTE(SHR(Status, 8));
Rotated := ROL(Pattern, 1);
Masked := Status AND 16#00F0;
(* @end *)
END_PROGRAM
