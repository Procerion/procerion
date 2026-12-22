(* EV charging in the cheapest hours (Procerion template, MIT).
   The data source Prices fetches today's and tomorrow's spot prices for PriceArea from
   hvakosterstrommen.no once an hour into Prices (FB_PRICE_SERIES). Plan (FB_PRICE_OPTIMIZER)
   picks the cheapest hours before the car must be ready, for the energy still missing, and the
   OCPP central system on the PLC gives the charger its current limit: MaxCurrentA in a planned
   hour, 0 A (pause) otherwise.
   Mode: 0 off, 1 cheapest hours, 2 charge now. Without prices (no internet, the series has run
   out) the car charges at once when ChargeWithoutPrices is TRUE.
   Times are seconds since 1970 in UTC. The local time comes from the price series: its first
   period starts at local midnight (UtcOffsetMinutes is used until a series has come). *)
PROGRAM Main
VAR
    (* Settings: the HMI's settings page *)
    PriceArea : STRING[8] := 'NO3';         (* NO1 … NO5, in the data source's address *)
    Mode : INT := 1;                         (* 0 off, 1 cheapest hours, 2 charge now *)
    EnergyNeeded : REAL := 20.0;             (* kWh to add while the car is plugged in *)
    ReadyHour : INT := 7;                    (* the car is ready at this local hour *)
    MaxCurrentA : REAL := 32.0;              (* the charger's current when it charges *)
    Phases : INT := 1;                       (* 1 or 3 *)
    MaxPrice : REAL := 5.0;                  (* never charge above this price per kWh *)
    ChargeBelow : REAL := 0.0;               (* always charge at or below this price *)
    ChargeWithoutPrices : BOOL := TRUE;      (* charge at once when there are no prices *)
    UtcOffsetMinutes : INT := 60;            (* local time before the first price series *)

    (* OCPP: the charger CP1, the standard names of the OCPP setup tool *)
    Ev1_LimitA : REAL := 0.0;                (* Current limit [A] *)
    Ev1_Start : BOOL;                        (* Start (rising edge) *)
    Ev1_Stop : BOOL;                         (* Stop (rising edge) *)
    Ev1_Online : BOOL;                       (* Connected *)
    Ev1_Status : INT;                        (* Status *)
    Ev1_CarConnected : BOOL;                 (* Car plugged in *)
    Ev1_Charging : BOOL;                     (* Charging *)
    Ev1_PowerKW : REAL;                      (* Power [kW] *)
    Ev1_MeterKWh : LREAL;                    (* Meter [kWh] *)
    Ev1_SessionKWh : REAL;                   (* Session [kWh] *)
    Ev1_CurrentA : REAL;                     (* Current [A] *)
    Ev1_VoltageV : REAL;                     (* Voltage [V] *)
    Ev1_Transaction : DINT;                  (* Transaction *)
    Ev1_IdTag : STRING;                      (* Id tag *)
    Ev1_Error : STRING;                      (* Error code *)
    Ev1_LimitAccepted : BOOL;                (* Limit accepted *)

    (* Prices and the plan *)
    Now : LINT;
    Prices : FB_PRICE_SERIES;
    Plan : FB_PRICE_OPTIMIZER;
    PowerKW : REAL;
    Remaining : REAL;
    LocalOffset : LINT;
    LocalNow : LINT;
    Deadline : LINT;
    Charge : BOOL;
    StartAsked : BOOL;

    (* Shown on the HMI *)
    PriceNow : REAL;
    PlannedHours : REAL;
    PlannedCost : REAL;
    StateText : STRING[48];
    NextStartText : STRING[8];
    ReadyText : STRING[8];
    PricesMissing : BOOL;
    PlanShort : BOOL;
END_VAR
VAR_TEMP
    Seconds : LINT;
    Hour : LINT;
    Minute : LINT;
END_VAR

Now := UTC_SECONDS();
Prices(Now := Now);

(* The local time: the first period of the series starts at local midnight. *)
IF Prices.Periods > 0 THEN
    LocalOffset := (86400 - (Prices.PeriodStart[1] MOD 86400)) MOD 86400;
    IF LocalOffset > 43200 THEN
        LocalOffset := LocalOffset - 86400;
    END_IF;
ELSE
    LocalOffset := INT_TO_LINT(UtcOffsetMinutes) * 60;
END_IF;
LocalNow := Now + LocalOffset;

(* The car must be ready at ReadyHour: today, or tomorrow when that has passed. *)
Deadline := Now - (LocalNow MOD 86400) + INT_TO_LINT(ReadyHour) * 3600;
IF Deadline <= Now THEN
    Deadline := Deadline + 86400;
END_IF;

PowerKW := INT_TO_REAL(Phases) * 230.0 * MaxCurrentA / 1000.0;
IF Ev1_CarConnected THEN
    Remaining := EnergyNeeded - Ev1_SessionKWh;
ELSE
    Remaining := EnergyNeeded;
END_IF;
IF Remaining < 0.0 THEN
    Remaining := 0.0;
END_IF;

Plan(Series := Prices, Now := Now, Deadline := Deadline, EnergyNeeded := Remaining,
    Power := PowerKW, MaxPrice := MaxPrice, ChargeBelow := ChargeBelow);

PricesMissing := NOT Prices.Valid;
PlanShort := Mode = 1 AND Prices.Valid AND Ev1_CarConnected AND Remaining > 0.0 AND NOT Plan.Feasible;

(* What the charger does. *)
IF Mode = 0 THEN
    Charge := FALSE;
    StateText := 'Off';
ELSIF NOT Ev1_Online THEN
    Charge := FALSE;
    StateText := 'The charger is not connected';
ELSIF NOT Ev1_CarConnected THEN
    Charge := FALSE;
    StateText := 'No car plugged in';
ELSIF Mode = 2 THEN
    Charge := TRUE;
    StateText := 'Charging now';
ELSIF NOT Prices.Valid THEN
    Charge := ChargeWithoutPrices;
    IF Charge THEN
        StateText := 'No prices: charging now';
    ELSE
        StateText := 'No prices: waiting';
    END_IF;
ELSIF Remaining <= 0.0 THEN
    Charge := FALSE;
    StateText := 'Done';
ELSIF Plan.Charge THEN
    Charge := TRUE;
    StateText := 'Charging in a cheap hour';
ELSE
    Charge := FALSE;
    StateText := 'Waiting for a cheap hour';
END_IF;

IF Charge THEN
    Ev1_LimitA := MaxCurrentA;
ELSE
    Ev1_LimitA := 0.0;
END_IF;

(* A charger that waits for a start gets one remote start per plug-in. *)
Ev1_Start := FALSE;
IF NOT Ev1_CarConnected THEN
    StartAsked := FALSE;
ELSIF Charge AND Ev1_Transaction = 0 AND NOT StartAsked THEN
    Ev1_Start := TRUE;
    StartAsked := TRUE;
END_IF;

(* For the HMI. *)
PriceNow := Prices.CurrentPrice;
PlannedHours := DINT_TO_REAL(Plan.PlannedPeriods);
PlannedCost := Plan.PlannedCost;
Seconds := (Deadline + LocalOffset) MOD 86400;
Hour := Seconds / 3600;
Minute := (Seconds MOD 3600) / 60;
ReadyText := CONCAT(RIGHT(CONCAT('0', LINT_TO_STRING(Hour)), 2), ':', RIGHT(CONCAT('0', LINT_TO_STRING(Minute)), 2));
IF Plan.NextStart > 0 AND Mode = 1 AND Prices.Valid THEN
    Seconds := (Plan.NextStart + LocalOffset) MOD 86400;
    Hour := Seconds / 3600;
    Minute := (Seconds MOD 3600) / 60;
    NextStartText := CONCAT(RIGHT(CONCAT('0', LINT_TO_STRING(Hour)), 2), ':', RIGHT(CONCAT('0', LINT_TO_STRING(Minute)), 2));
ELSE
    NextStartText := '--:--';
END_IF;
END_PROGRAM
