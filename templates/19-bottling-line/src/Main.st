(* Supervision, ten times a second: the kind of bottle, the causes of the stops and the figures. *)
PROGRAM Main
VAR
    OrderSize : UDINT := 2400;      (* good bottles; the line then stops *)
    ResetFigures : BOOL;            (* the HMI: a new order *)
    Cause : INT := 10;              (* why the line stands still; see FC_CauseText *)
    CauseText : STRING[30];
    CauseTime : REAL;               (* for how long [s] *)
    Oee : FB_Oee;
    Book : FB_StopBook;
    Made : UDINT;                   (* good bottles of the order *)
    LeftToMake : UDINT;
    ReadyIn : REAL;                 (* at the rate now [min] *)
    OrderShare : REAL;              (* [%] *)
    TotalFrom : UDINT;              (* the counters when the order began *)
    GoodFrom : UDINT;
    CasesFrom : UDINT;
    TotalBefore : UDINT;
    RunsFor : REAL;                 (* since the start [s] *)
    New : INT;
END_VAR
(* The kind of bottle on the line. *)
CASE ActiveFormat OF
    1: Bottle := F033;
    3: Bottle := F100;
    4: Bottle := OwnFormat;
ELSE
    Bottle := F050;
END_CASE;

ResetFigures := ResetFigures OR NewRound;
NewRound := FALSE;
IF ResetFigures THEN
    TotalFrom := TotalBottles;
    GoodFrom := GoodBottles;
    CasesFrom := Cases;
END_IF;
Figures.Total := TotalBottles - TotalFrom;
Figures.Good := GoodBottles - GoodFrom;
Figures.Rejected := Figures.Total - Figures.Good;
Figures.Cases := Cases - CasesFrom;
Figures.Rate := Figures.Rate + (UDINT_TO_REAL(TotalBottles - TotalBefore) * 600.0 - Figures.Rate) * 0.005;
TotalBefore := TotalBottles;

RunsFor := SEL(Order.Running, 0.0, RunsFor + 0.1);
(* The cause stays until the line runs again. *)
New := Cause;
IF EStopTrip THEN
    New := 7;
ELSIF GuardTrip THEN
    New := 5;
ELSIF RejectTrip THEN
    New := 6;
ELSIF CapTrip THEN
    New := 4;
ELSIF AirTrip THEN
    New := 9;
ELSIF Order.Changing THEN
    New := 8;
ELSIF Order.Planned AND Cause <> 8 THEN
    New := 10;
ELSIF Order.Running THEN
    New := 0;
    IF Starved AND RunsFor > 6.0 THEN
        New := 1;
    ELSIF Blocked AND RunsFor > 6.0 THEN
        New := 2;
    ELSIF Sens.Level < 25.0 THEN
        New := 3;
    END_IF;
END_IF;
CauseTime := SEL(New = Cause, 0.0, CauseTime + 0.1);
Cause := New;
CauseText := FC_CauseText(Cause);

Oee(Reset := ResetFigures, Seconds := 0.1, Planned := Cause <> 10, Runs := Cause = 0, Total := Figures.Total, Good := Figures.Good,
    BestSeconds := 60.0 / MAX(1.0, Bottle.BestRate));
Book(Reset := ResetFigures, Cause := Cause, Seconds := 0.1);
Figures.Availability := Oee.Availability;
Figures.Performance := Oee.Performance;
Figures.Quality := Oee.Quality;
Figures.OEE := Oee.OEE;
Figures.PlannedMin := LREAL_TO_REAL(Oee.PlannedTime / 60.0);
Figures.RunMin := LREAL_TO_REAL(Oee.RunTime / 60.0);
Figures.Stops := Book.Stops;
Figures.MinutesBetween := Figures.RunMin / UDINT_TO_REAL(MAX(1, Book.Stops));
Figures.LongestStop := 'None';
IF Book.Worst > 0 THEN
    Figures.LongestStop := FC_CauseText(Book.Worst);
END_IF;

Made := Figures.Good;
LeftToMake := 0;
IF OrderSize > Made THEN
    LeftToMake := OrderSize - Made;
END_IF;
OrderReady := LeftToMake = 0;
OrderShare := 100.0 - 100.0 * UDINT_TO_REAL(LeftToMake) / UDINT_TO_REAL(MAX(1, OrderSize));
ReadyIn := UDINT_TO_REAL(LeftToMake) / MAX(1.0, Figures.Rate);
ResetFigures := FALSE;
END_PROGRAM
