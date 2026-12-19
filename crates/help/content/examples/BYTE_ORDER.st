PROGRAM Main
VAR
(* @declare *)
    Measured : DINT := 16#01020304;
    ToSend : DINT;
    Received : DINT;
    Level : REAL := 1.5;
    LevelOk : BOOL;
    Code : WORD := 16#1299;
    CodeOk : BOOL;
(* @end *)
END_VAR
(* @insert *)
ToSend := TO_BIG_ENDIAN(Measured);
Received := FROM_BIG_ENDIAN(ToSend);
LevelOk := IS_VALID(Level);
CodeOk := IS_VALID_BCD(Code);
ASSERT(Received = Measured);
(* @end *)
END_PROGRAM
