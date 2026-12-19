(* Procerion brewing template / MIT
   A fermentation profile: pitch, active fermentation, diacetyl rest and cold crash, each
   with its temperature and length in days. The fermenter is cooled and heated on/off with a
   hysteresis around the setpoint. Manual holds the operator's setpoint instead of the
   profile's; the days go on.

   Phases: 0 Idle, 1 Pitch (until the wort is at the pitch temperature), 2 Active,
   3 Diacetyl rest, 4 Cold crash, 5 Done (held at the crash temperature). *)
FUNCTION_BLOCK FB_Fermentation
VAR_INPUT
    CycleTime : TIME := T#100ms;
    (* Simulation: time runs this many times faster. *)
    Speed : REAL := 1.0;
    Temperature : REAL;
    (* Commands from the HMI or the brew day (TRUE once). *)
    Start : BOOL;
    Stop : BOOL;
    Manual : BOOL;
    ManualSetpoint : REAL := 18.0;
    (* The profile: written by the Recipe Manager or the HMI's recipe page. *)
    PitchTemp : REAL := 18.0;
    ActiveTemp : REAL := 18.0;
    ActiveDays : REAL := 7.0;
    RestTemp : REAL := 21.0;
    RestDays : REAL := 3.0;
    CrashTemp : REAL := 2.0;
    CrashDays : REAL := 4.0;
    Hysteresis : REAL := 0.3;
    DayLength : TIME := T#24h;
END_VAR
VAR_OUTPUT
    Phase : INT;
    PhaseName : STRING[24] := 'Idle';
    Active : BOOL;
    Setpoint : REAL;
    Cooling : BOOL;
    Heating : BOOL;
    (* Days since the start, and of the whole profile. *)
    Day : REAL;
    TotalDays : REAL;
    DayText : STRING[24] := 'Day 0 / 14';
    Progress : REAL;
    (* The phases for the HMI's timeline: done, and the one now. *)
    PitchDone : BOOL;
    ActiveDone : BOOL;
    RestDone : BOOL;
    CrashDone : BOOL;
    PhasePitch : BOOL;
    PhaseActive : BOOL;
    PhaseRest : BOOL;
    PhaseCrash : BOOL;
END_VAR
VAR
    Seconds : REAL;
    DaySeconds : REAL;
    ActiveFrom : REAL;
END_VAR

Seconds := TIME_TO_REAL(CycleTime) / 1000.0 * Speed;
DaySeconds := MAX(TIME_TO_REAL(DayLength) / 1000.0, 1.0);
TotalDays := ActiveDays + RestDays + CrashDays;

IF Stop THEN
    Stop := FALSE;
    Phase := 0;
END_IF;
IF Start THEN
    Start := FALSE;
    Phase := 1;
    Day := 0.0;
    ActiveFrom := 0.0;
END_IF;

IF Phase > 0 THEN
    Day := Day + Seconds / DaySeconds;
END_IF;

CASE Phase OF
    0:
        PhaseName := 'Idle';
        Setpoint := 0.0;
    1:
        PhaseName := 'Pitch yeast';
        Setpoint := PitchTemp;
        IF Temperature <= PitchTemp + 1.0 THEN
            Phase := 2;
            ActiveFrom := Day;
        END_IF;
    2:
        PhaseName := 'Active fermentation';
        Setpoint := ActiveTemp;
        IF Day >= ActiveFrom + ActiveDays THEN
            Phase := 3;
        END_IF;
    3:
        PhaseName := 'Diacetyl rest';
        Setpoint := RestTemp;
        IF Day >= ActiveFrom + ActiveDays + RestDays THEN
            Phase := 4;
        END_IF;
    4:
        PhaseName := 'Cold crash';
        Setpoint := CrashTemp;
        IF Day >= ActiveFrom + TotalDays THEN
            Phase := 5;
        END_IF;
    5:
        PhaseName := 'Done';
        Setpoint := CrashTemp;
END_CASE;

Active := Phase > 0;
IF Manual AND Active THEN
    Setpoint := ManualSetpoint;
END_IF;

(* On/off with a hysteresis; never both. *)
IF NOT Active THEN
    Cooling := FALSE;
    Heating := FALSE;
ELSE
    IF Temperature > Setpoint + Hysteresis THEN
        Cooling := TRUE;
    ELSIF Temperature <= Setpoint THEN
        Cooling := FALSE;
    END_IF;
    IF Temperature < Setpoint - Hysteresis THEN
        Heating := TRUE;
    ELSIF Temperature >= Setpoint THEN
        Heating := FALSE;
    END_IF;
END_IF;

PhasePitch := Phase = 1;
PhaseActive := Phase = 2;
PhaseRest := Phase = 3;
PhaseCrash := Phase = 4;
PitchDone := Phase >= 2;
ActiveDone := Phase >= 3;
RestDone := Phase >= 4;
CrashDone := Phase >= 5;
IF TotalDays > 0.0 THEN
    Progress := LIMIT(0.0, Day / TotalDays * 100.0, 100.0);
END_IF;
DayText := CONCAT('Day ', DINT_TO_STRING(REAL_TO_DINT(MAX(MIN(Day, TotalDays) - 0.5, 0.0))));
DayText := CONCAT(DayText, ' / ');
DayText := CONCAT(DayText, DINT_TO_STRING(REAL_TO_DINT(TotalDays)));
END_FUNCTION_BLOCK
