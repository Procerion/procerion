(* Knows each bottle from the filler to the reject bin, and closes the filling valves: 10 ms. *)
PROGRAM Tracking
VAR
    Share : REAL := 0.3;            (* how much the last bottle counts for its nozzle *)
    EntryBefore : BOOL;
    ExitBefore : BOOL;
    CapsBefore : UDINT;
    Clock : REAL;                   (* since the valves opened [s] *)
    WasFilling : BOOL;
    Head : REAL := 1.0;             (* the juice above the nozzles presses: 1 at 60 % in the tank *)
    Track : FB_BottleTrack;
    Weigher : FB_Checkweigher;
    Rejects : FB_RejectTrack;
    Nozzle : ARRAY[1..4] OF FB_NozzleFlow;
    OpenFor : ARRAY[1..4] OF REAL;  (* [s] *)
    WasOpen : ARRAY[1..4] OF REAL;  (* in the bottles that leave now [s] *)
    Juice : ARRAY[1..4] OF REAL;    (* the last bottle of each nozzle [g] *)
    LastJuice : REAL;               (* the last bottle [g] *)
    LastNozzle : INT;
    WeightOk : BOOL := TRUE;
    BottleOk : BOOL := TRUE;
    BadWeight : UDINT;              (* rejected for this *)
    BadCap : UDINT;                 (* or this *)
    CapsWrong : INT;                (* in a row *)
    Leaves : BOOL;
    From : INT;
    I : INT;
END_VAR
(* Bottles into and out of the filler. *)
IF Order.Changing THEN
    Inside := 0;
END_IF;
IF Sens.EntryEye AND NOT EntryBefore THEN
    Inside := Inside + 1;
END_IF;
Leaves := Sens.ExitEye AND NOT ExitBefore AND Inside > 0;
From := 0;
IF Leaves THEN
    From := LIMIT(1, 5 - Inside, 4);
    Inside := Inside - 1;
END_IF;
EntryBefore := Sens.EntryEye;
ExitBefore := Sens.ExitEye;

(* Each valve is open for as long as its own nozzle needs, counted as seconds at 60 % in the tank. *)
IF Filling AND NOT WasFilling THEN
    Clock := 0.0;
    Head := SQRT(MAX(10.0, Sens.Level) / 60.0);
    FOR I := 1 TO 4 DO
        WasOpen[I] := OpenFor[I];
    END_FOR;
END_IF;
WasFilling := Filling;
Cmd.Valve1 := Filling AND Clock * Head < WasOpen[1] - 0.005;
Cmd.Valve2 := Filling AND Clock * Head < WasOpen[2] - 0.005;
Cmd.Valve3 := Filling AND Clock * Head < WasOpen[3] - 0.005;
Cmd.Valve4 := Filling AND Clock * Head < WasOpen[4] - 0.005;
Clock := Clock + 0.01;
FillDone := Filling AND NOT (Cmd.Valve1 OR Cmd.Valve2 OR Cmd.Valve3 OR Cmd.Valve4);

(* The checkweigher, and what the bottle was. *)
Weigher(Eye := Sens.ScaleEye, Signal := Sens.Weight, Moving := Cmd.BeltOut);
Track(Clear := Order.Changing, Filled := Leaves, Nozzle := SEL(Purging, From, 0), Seconds := SEL(Leaves, 0.0, WasOpen[MAX(1, From)]),
    Capped := CapCount <> CapsBefore, CapOk := CapGood, Weighed := Weigher.Done);
IF CapCount <> CapsBefore THEN
    CapsWrong := SEL(CapGood, CapsWrong + 1, 0);
END_IF;
CapsBefore := CapCount;
IF ResetTrips THEN
    CapsWrong := 0;
    RejectMissed := FALSE;
END_IF;
CapsFail := CapsWrong >= 3;
IF Weigher.Done THEN
    LastJuice := Weigher.Weight - Bottle.Tare;
    LastNozzle := Track.OutNozzle;
    WeightOk := LastNozzle > 0 AND ABS(LastJuice - Bottle.Target) <= Bottle.Tolerance;
    BottleOk := WeightOk AND Track.OutCapOk;
    TotalBottles := TotalBottles + 1;
    IF BottleOk THEN
        GoodBottles := GoodBottles + 1;
    ELSIF WeightOk OR NOT Track.OutCapOk AND LastNozzle > 0 THEN
        BadCap := BadCap + 1;
    ELSE
        BadWeight := BadWeight + 1;
    END_IF;
END_IF;
FOR I := 1 TO 4 DO
    Nozzle[I](Weighed := Weigher.Done AND LastNozzle = I, Juice := LastJuice, Seconds := Track.OutSeconds, Target := Bottle.Target, Share := Share);
    OpenFor[I] := Nozzle[I].OpenFor;
    IF Weigher.Done AND LastNozzle = I THEN
        Juice[I] := LastJuice;
    END_IF;
END_FOR;
Flow1 := Nozzle[1].Flow;
Flow2 := Nozzle[2].Flow;
Flow3 := Nozzle[3].Flow;
Flow4 := Nozzle[4].Flow;

(* The bad ones go into the bin. *)
Rejects(Bad := Weigher.Done AND NOT BottleOk, Belt := Sens.Encoder, InBin := Sens.RejectEye, Clear := Order.Changing);
Cmd.Reject := Rejects.Push AND NOT EStopTrip;
IF Rejects.Missed THEN
    RejectMissed := TRUE;
END_IF;
LineEmpty := Inside = 0 AND Track.Count = 0 AND Rejects.Pending = 0;
END_PROGRAM
