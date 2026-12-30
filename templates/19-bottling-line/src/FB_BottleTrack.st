(* Remembers the bottles between the filler and the checkweigher: which nozzle filled each of them, for
   how long, and whether its cap is good. The bottles cannot pass each other, so first in is first out. *)
FUNCTION_BLOCK FB_BottleTrack
VAR_INPUT
    Clear : BOOL;                   (* the line is empty *)
    Filled : BOOL;                  (* one call: a bottle leaves the filler *)
    Nozzle : INT;                   (* 0: not filled to the end *)
    Seconds : REAL;                 (* how long its valve was open *)
    Capped : BOOL;                  (* one call: the capper is done with the next one *)
    CapOk : BOOL;
    Weighed : BOOL;                 (* one call: the first one leaves the checkweigher *)
END_VAR
VAR_OUTPUT
    Count : INT;                    (* bottles on their way *)
    OutNozzle : INT;                (* of the bottle that was weighed *)
    OutSeconds : REAL;
    OutCapOk : BOOL;
    Lost : BOOL;                    (* a bottle was weighed that nobody had filled *)
END_VAR
VAR
    Nozzles : ARRAY[0..39] OF INT;
    Times : ARRAY[0..39] OF REAL;
    CapsOk : ARRAY[0..39] OF BOOL;
    First : INT;                    (* the next to be weighed *)
    Uncapped : INT;                 (* bottles that wait for the capper, the last ones *)
    Slot : INT;
END_VAR
Lost := FALSE;
IF Clear THEN
    Count := 0;
    Uncapped := 0;
    First := 0;
    RETURN;
END_IF;
IF Filled AND Count < 40 THEN
    Slot := (First + Count) MOD 40;
    Nozzles[Slot] := Nozzle;
    Times[Slot] := Seconds;
    CapsOk[Slot] := FALSE;
    Count := Count + 1;
    Uncapped := Uncapped + 1;
END_IF;
IF Capped AND Uncapped > 0 THEN
    CapsOk[(First + Count - Uncapped) MOD 40] := CapOk;
    Uncapped := Uncapped - 1;
END_IF;
IF Weighed THEN
    OutNozzle := 0;
    OutSeconds := 0.0;
    OutCapOk := FALSE;
    Lost := Count = 0;
    IF NOT Lost THEN
        OutNozzle := Nozzles[First];
        OutSeconds := Times[First];
        OutCapOk := CapsOk[First];
        First := (First + 1) MOD 40;
        Count := Count - 1;
        Uncapped := MIN(Uncapped, Count);
    END_IF;
END_IF;
END_FUNCTION_BLOCK
