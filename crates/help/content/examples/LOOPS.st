(* @fields 0, 9 *)
PROGRAM Main
VAR
(* @declare *)
    Values : ARRAY[0..9] OF INT;
    i : INT;
    Found : INT;
(* @end *)
END_VAR
(* @insert *)
FOR i := 0 TO 9 DO
    Values[i] := i * i;
END_FOR;

Found := -1;
i := 0;
WHILE i <= 9 AND Found < 0 DO
    IF Values[i] > 20 THEN
        Found := i;
    END_IF;
    i := i + 1;
END_WHILE;

i := 0;
REPEAT
    i := i + 2;
UNTIL i >= 8
END_REPEAT;
(* @end *)
END_PROGRAM
