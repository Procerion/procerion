(* Keeps the mean power of the clock hour under a limit, as the grid tariff counts it: tells how many
   steps of a load may be on. *)
FUNCTION_BLOCK FB_PowerGuard
VAR_INPUT
    PowerKW : REAL;                 (* the main meter, with the load in it *)
    HourOfDay : REAL;               (* [h] *)
    Seconds : REAL;                 (* time gone since the last call *)
    LimitKW : REAL := 50.0;         (* the mean of an hour *)
    StepKW : REAL := 10.0;          (* one step of the load *)
    MostSteps : INT := 3;
    Restart : BOOL;                 (* begins a new hour *)
END_VAR
VAR_OUTPUT
    Forecast : REAL;                (* the hour's mean, if the power stays as it is [kW] *)
    LastHour : REAL;                (* [kW] *)
    Highest : REAL;                 (* of the whole hours so far [kW] *)
    Steps : INT;                    (* allowed now *)
END_VAR
VAR
    Used : LREAL;                   (* in this hour [kWh] *)
    Seen : INT := -1;               (* the hour *)
    Whole : BOOL;                   (* this hour was followed from its start *)
    Remaining : REAL;               (* of the hour [h] *)
    Waited : REAL;                  (* since the last change [s] *)
    ThisHour : INT;
END_VAR
ThisHour := REAL_TO_INT(HourOfDay - 0.5);
IF Restart OR Seen < 0 THEN
    Seen := ThisHour;
    (* As if the power had been the same since the hour began. *)
    Used := REAL_TO_LREAL(PowerKW * LIMIT(0.0, HourOfDay - INT_TO_REAL(ThisHour), 1.0));
    Whole := FALSE;
ELSIF ThisHour <> Seen THEN
    Seen := ThisHour;
    LastHour := LREAL_TO_REAL(Used);
    IF Whole THEN
        Highest := MAX(Highest, LastHour);
    END_IF;
    Used := 0.0;
    Whole := TRUE;
END_IF;
Used := Used + REAL_TO_LREAL(PowerKW * Seconds / 3600.0);
Remaining := LIMIT(0.0, 1.0 - (HourOfDay - INT_TO_REAL(ThisHour)), 1.0);
Forecast := LREAL_TO_REAL(Used) + PowerKW * Remaining;

(* A step changes the forecast by its power in what is left of the hour. *)
Waited := Waited + Seconds;
IF Forecast > LimitKW AND Waited >= 60.0 AND Steps > 0 THEN
    Steps := Steps - 1;
    Waited := 0.0;
ELSIF Forecast + 1.2 * StepKW * MAX(Remaining, 0.2) < LimitKW AND Waited >= 300.0 AND Steps < MostSteps THEN
    Steps := Steps + 1;
    Waited := 0.0;
END_IF;
END_FUNCTION_BLOCK
