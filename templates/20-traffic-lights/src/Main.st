(* Supervision, once a second: the time of day and how it goes. *)
PROGRAM Main
VAR
    NightFlash : BOOL;              (* the HMI: the signals flash at night *)
    NightFrom : REAL := 23.0;       (* [h] *)
    NightTo : REAL := 5.5;          (* [h] *)
    ResetFigures : BOOL;            (* the HMI or Demo *)
    ClockText : STRING[8];
    PeopleFrom : UDINT;             (* the counters at the reset *)
    LostMainFrom : LREAL;
    LostLeftFrom : LREAL;
    LostSideFrom : LREAL;
    LostWalkFrom : LREAL;
    MainFrom : UDINT;
    LeftFrom : UDINT;
    SideFrom : UDINT;
    CarsBefore : UDINT;
    LostBefore : LREAL;
    CycleTime : REAL;
    LeftMain : BOOL;                (* another road has had green since *)
    MainBefore : BOOL;
    CarsMain : UDINT;
    CarsLeft : UDINT;
    CarsSide : UDINT;
    LostMain : LREAL;
    LostLeft : LREAL;
    LostSide : LREAL;
    New : REAL;
    H : REAL;
END_VAR
H := LREAL_TO_REAL(Hour);
ClockText := FC_HourText(H);
NightWanted := ForceNight OR NightFlash AND (H >= NightFrom OR H < NightTo);

IF ResetFigures THEN
    MainFrom := CountMain;
    LeftFrom := CountLeft;
    SideFrom := CountSide;
    PeopleFrom := CountWalk;
    LostMainFrom := LossMain;
    LostLeftFrom := LossLeft;
    LostSideFrom := LossSide;
    LostWalkFrom := LossWalk;
    ResetFigures := FALSE;
END_IF;
CarsMain := CountMain - MainFrom;
CarsLeft := CountLeft - LeftFrom;
CarsSide := CountSide - SideFrom;
LostMain := LossMain - LostMainFrom;
LostLeft := LossLeft - LostLeftFrom;
LostSide := LossSide - LostSideFrom;
Figures.Cars := CarsMain + CarsLeft + CarsSide;
Figures.People := CountWalk - PeopleFrom;
Figures.WaitMain := LREAL_TO_REAL(LostMain / UDINT_TO_LREAL(MAX(1, CarsMain)));
Figures.WaitLeft := LREAL_TO_REAL(LostLeft / UDINT_TO_LREAL(MAX(1, CarsLeft)));
Figures.WaitSide := LREAL_TO_REAL(LostSide / UDINT_TO_LREAL(MAX(1, CarsSide)));
Figures.WaitCars := LREAL_TO_REAL((LostMain + LostLeft + LostSide) / UDINT_TO_LREAL(MAX(1, Figures.Cars)));
Figures.WaitWalk := LREAL_TO_REAL((LossWalk - LostWalkFrom) / UDINT_TO_LREAL(MAX(1, Figures.People)));

(* The last hundred cars or so, and the last five minutes. *)
New := UDINT_TO_REAL(CountMain + CountLeft + CountSide - CarsBefore);
IF New > 0.0 THEN
    Figures.WaitNow := Figures.WaitNow + MIN(1.0, 0.01 * New) * (LREAL_TO_REAL(LossMain + LossLeft + LossSide - LostBefore) / New - Figures.WaitNow);
END_IF;
Figures.CarsPerHour := Figures.CarsPerHour + (3600.0 * New - Figures.CarsPerHour) / 300.0;
CarsBefore := CountMain + CountLeft + CountSide;
LostBefore := LossMain + LossLeft + LossSide;

(* A round of the signals: from one green for the main road to the next, with others between. *)
CycleTime := CycleTime + 1.0;
IF MainRoad.State = 0 AND (LeftTurn.State = 2 OR SideRoad.State = 2) THEN
    LeftMain := TRUE;
END_IF;
IF MainRoad.State = 2 AND NOT MainBefore THEN
    IF LeftMain THEN
        Figures.Cycle := CycleTime;
    END_IF;
    CycleTime := 0.0;
    LeftMain := FALSE;
END_IF;
MainBefore := MainRoad.State = 2;
END_PROGRAM
