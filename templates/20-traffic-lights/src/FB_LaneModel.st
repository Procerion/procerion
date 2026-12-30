(* One lane with its cars, the one in front first. Each keeps the speed at which it can still stop
   behind the next one. Only for the model. *)
FUNCTION_BLOCK FB_LaneModel
VAR_INPUT
    Go : BOOL;                      (* green, or the way is free *)
    Ends : BOOL;                    (* yellow: those who cannot stop go on *)
    PerHour : REAL;                 (* cars *)
    Chance : REAL;                  (* 0 to 1, new for each call *)
    Bus : BOOL;                     (* turns TRUE: the next one is a bus *)
    Ambulance : BOOL;
    Speed : REAL := 13.9;           (* [m/s] *)
END_VAR
VAR_OUTPUT
    Queue : INT;                    (* cars that stand still *)
    Cars : UDINT;                   (* over the stop line *)
    WaitSum : LREAL;                (* of all of them, against driving straight through [s] *)
    BusWait : REAL;                 (* the last one [s] *)
    AmbulanceWait : REAL;           (* the last one [s] *)
    AtStop : BOOL;                  (* the loop at the stop line *)
    AtFar : BOOL;                   (* the loop 35 m before *)
    BusNear : BOOL;
    AmbulanceNear : BOOL;
    Near : BOOL;                    (* a car less than 60 m away, or in the junction *)
    Cells : ARRAY[1..24] OF BOOL;   (* for the map: 8 m each, the stop line after the eleventh *)
END_VAR
VAR
    N : INT;
    Place : ARRAY[1..30] OF REAL;   (* of the front; 0 is the stop line [m] *)
    V : ARRAY[1..30] OF REAL;       (* [m/s] *)
    Age : ARRAY[1..30] OF REAL;     (* [s] *)
    Kind : ARRAY[1..30] OF INT;     (* 0 car, 1 bus, 2 ambulance *)
    Outside : INT;                  (* cars that wait for room in the lane *)
    NextKind : INT;
    BusBefore : BOOL;
    AmbulanceBefore : BOOL;
    Safe : REAL;
    Room : REAL;
    Lead : REAL;
    LeadV : REAL;
    X : REAL;
    Lost : REAL;
    I : INT;
    Cell : INT;
END_VAR
VAR CONSTANT
    DT : REAL := 0.1;               (* [s] *)
    FROM_M : REAL := -110.0;        (* where they appear [m] *)
    TO_M : REAL := 108.0;           (* and disappear [m] *)
END_VAR
IF Bus AND NOT BusBefore THEN
    NextKind := 1;
END_IF;
IF Ambulance AND NOT AmbulanceBefore THEN
    NextKind := 2;
END_IF;
BusBefore := Bus;
AmbulanceBefore := Ambulance;
IF Chance < PerHour * DT / 3600.0 OR NextKind > 0 AND Outside = 0 THEN
    Outside := Outside + 1;
END_IF;
IF Outside > 0 AND N < 30 THEN
    Room := 100.0;
    IF N > 0 THEN
        Room := Place[N] - FROM_M;
    END_IF;
    IF Room > 14.0 THEN
        N := N + 1;
        Place[N] := FROM_M;
        V[N] := Speed;
        IF N > 1 THEN
            V[N] := MIN(Speed, V[N - 1] + 2.0);
        END_IF;
        Age[N] := 0.0;
        Kind[N] := NextKind;
        NextKind := 0;
        Outside := Outside - 1;
    END_IF;
END_IF;
WaitSum := WaitSum + INT_TO_REAL(Outside) * DT;

FOR I := 1 TO 24 DO
    Cells[I] := FALSE;
END_FOR;
Queue := Outside;
AtStop := FALSE;
AtFar := FALSE;
BusNear := FALSE;
AmbulanceNear := FALSE;
Near := FALSE;
Lead := 1000.0;
LeadV := Speed;
FOR I := 1 TO N DO
    X := Place[I];
    Room := MAX(0.0, Lead - 7.0 - X);
    Safe := MIN(Speed, SQRT(9.0 + LeadV * LeadV + 6.0 * Room) - 3.0);
    IF X < 0.0 AND NOT Go AND NOT (Ends AND X > -V[I] * V[I] / 7.0) THEN
        Safe := MIN(Safe, SQRT(9.0 + 6.0 * MAX(0.0, -1.0 - X)) - 3.0);
    END_IF;
    V[I] := MAX(0.0, MIN(V[I] + 2.0 * DT, Safe));
    Age[I] := Age[I] + DT;
    Place[I] := X + V[I] * DT;
    IF X < 0.0 AND Place[I] >= 0.0 THEN
        Lost := MAX(0.0, Age[I] + FROM_M / Speed);
        Cars := Cars + 1;
        WaitSum := WaitSum + Lost;
        IF Kind[I] = 1 THEN
            BusWait := Lost;
        ELSIF Kind[I] = 2 THEN
            AmbulanceWait := Lost;
        END_IF;
    END_IF;
    X := Place[I];
    Lead := X;
    LeadV := V[I];
    IF X < 0.0 THEN
        IF V[I] < 1.0 THEN
            Queue := Queue + 1;
        END_IF;
        BusNear := BusNear OR Kind[I] = 1;
        AmbulanceNear := AmbulanceNear OR Kind[I] = 2;
    END_IF;
    AtStop := AtStop OR X > -6.0 AND X - 4.5 < -1.0;
    AtFar := AtFar OR X > -35.0 AND X - 4.5 < -33.0;
    Near := Near OR X > -60.0 AND X < 20.0;
    Cell := REAL_TO_INT((X + 88.0) / 8.0 + 0.5);
    IF Cell >= 1 AND Cell <= 24 THEN
        Cells[Cell] := TRUE;
    END_IF;
END_FOR;
IF N > 0 AND Place[1] > TO_M THEN
    FOR I := 2 TO N DO
        Place[I - 1] := Place[I];
        V[I - 1] := V[I];
        Age[I - 1] := Age[I];
        Kind[I - 1] := Kind[I];
    END_FOR;
    N := N - 1;
END_IF;
END_FUNCTION_BLOCK
