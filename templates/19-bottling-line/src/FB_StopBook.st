(* Keeps the time and the number of the stops for each cause. *)
FUNCTION_BLOCK FB_StopBook
VAR_INPUT
    Reset : BOOL;
    Cause : INT;                    (* 0 runs, 1 to 9 *)
    Seconds : REAL;                 (* since the last call *)
END_VAR
VAR_OUTPUT
    Minutes : ARRAY[1..9] OF REAL;  (* [min] *)
    Share : ARRAY[1..9] OF REAL;    (* of all the time lost [%] *)
    Times : ARRAY[1..9] OF UDINT;
    Stops : UDINT;
    Worst : INT;                    (* the cause that has cost the most, 0 when none has *)
END_VAR
VAR
    Before : INT;
    Lost : REAL;                    (* [min] *)
    I : INT;
END_VAR
IF Reset THEN
    FOR I := 1 TO 9 DO
        Minutes[I] := 0.0;
        Times[I] := 0;
    END_FOR;
    Stops := 0;
    Worst := 0;
END_IF;
IF Cause >= 1 AND Cause <= 9 THEN
    Minutes[Cause] := Minutes[Cause] + Seconds / 60.0;
    IF Cause <> Before THEN
        Times[Cause] := Times[Cause] + 1;
        Stops := Stops + 1;
    END_IF;
    IF Worst = 0 THEN
        Worst := Cause;
    ELSIF Minutes[Cause] > Minutes[Worst] THEN
        Worst := Cause;
    END_IF;
END_IF;
Lost := 0.0;
FOR I := 1 TO 9 DO
    Lost := Lost + Minutes[I];
END_FOR;
FOR I := 1 TO 9 DO
    Share[I] := 100.0 * Minutes[I] / MAX(0.001, Lost);
END_FOR;
Before := Cause;
END_FUNCTION_BLOCK
