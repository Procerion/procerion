(* When each group may start: everyone it crosses has been red for as long as it takes to leave. *)
FUNCTION_BLOCK FB_Intergreen
VAR_INPUT
    State : ARRAY[1..5] OF INT;     (* of the groups; 0 is red *)
    RedFor : ARRAY[1..5] OF REAL;   (* [s] *)
    AfterCars : REAL := 2.0;        (* the last car has left [s] *)
    AfterPeople : REAL := 2.0;      (* on top of the green that flashes [s] *)
END_VAR
VAR_OUTPUT
    MayStart : ARRAY[1..5] OF BOOL;
END_VAR
VAR
    I : INT;
    J : INT;
END_VAR
FOR I := 1 TO 5 DO
    MayStart[I] := TRUE;
    FOR J := 1 TO 5 DO
        IF FC_Conflict(I, J) THEN
            IF State[J] <> 0 OR RedFor[J] < SEL(J >= 4, AfterCars, AfterPeople) THEN
                MayStart[I] := FALSE;
            END_IF;
        END_IF;
    END_FOR;
END_FOR;
END_FUNCTION_BLOCK
