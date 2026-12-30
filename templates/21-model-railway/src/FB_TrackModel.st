(* One train on the simulated track: 680 cm round, from the west end of the station. Track is 1 for track A and
   2 for B. The front is at Front, and the train covers Length behind it. Only for the simulation. *)
FUNCTION_BLOCK FB_TrackModel
VAR_INPUT
    Track : INT := 1;
    Length : REAL := 70.0;          (* [cm] *)
    Percent : REAL;                 (* what the decoder gets *)
    PutHome : BOOL;
END_VAR
VAR_OUTPUT
    Front : REAL := 150.0;          (* [cm] *)
    Speed : REAL;                   (* [cm/s] *)
    InBlock : ARRAY[1..7] OF BOOL;
    AtEnd : ARRAY[1..7] OF BOOL;    (* the last 30 cm of the block *)
    Cells : ARRAY[1..34] OF BOOL;   (* for the map: 20 cm each *)
END_VAR
VAR
    Begins : ARRAY[1..7] OF REAL := [0.0, 0.0, 160.0, 200.0, 320.0, 520.0, 640.0];
    Ends : ARRAY[1..7] OF REAL := [160.0, 160.0, 200.0, 320.0, 520.0, 640.0, 680.0];
    Now : TIME;
    Last : TIME;
    Dt : REAL;
    I : INT;
END_VAR

(* Whether some of the train is between two places. *)
METHOD Covers : BOOL
VAR_INPUT
    A : REAL;
    B : REAL;
END_VAR
VAR
    Past : REAL;
END_VAR
Past := Front - A;
IF Past <= 0.0 THEN
    Past := Past + 680.0;
END_IF;
Covers := Past < Length + (B - A);
END_METHOD

Now := TIME();
Dt := MIN(0.2, LINT_TO_REAL(TIME_TO_LINT(Now - Last)) / 1000.0);
Last := Now;
(* 40 cm/s at full speed; the decoder smooths it a little. *)
Speed := Speed + LIMIT(-60.0 * Dt, Percent * 0.4 - Speed, 60.0 * Dt);
Front := Front + Speed * Dt;
IF Front >= 680.0 THEN
    Front := Front - 680.0;
ELSIF Front < 0.0 THEN
    Front := Front + 680.0;
END_IF;
IF PutHome THEN
    Front := 150.0;
    Speed := 0.0;
END_IF;
FOR I := 1 TO 7 DO
    InBlock[I] := Covers(Begins[I], Ends[I]) AND (I > 2 OR I = Track);
    AtEnd[I] := Covers(Ends[I] - 30.0, Ends[I]) AND (I > 2 OR I = Track);
END_FOR;
FOR I := 1 TO 34 DO
    Cells[I] := Covers(INT_TO_REAL(I) * 20.0 - 10.5, INT_TO_REAL(I) * 20.0 - 9.5);
END_FOR;
END_FUNCTION_BLOCK
