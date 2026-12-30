(* Runs every 100 ms: energy, the capacitor bank and the list of voltage events. *)
PROGRAM Main
VAR
    Compensate : BOOL := TRUE;      (* the capacitor bank runs by itself *)
    Bank : FB_CapacitorBank;
    Energy : FB_EnergyMeter;
    ResetHighest : BOOL;            (* from the HMI *)
    Voltage : REAL;                 (* the mean of the phases [V] *)
    Current : REAL;                 (* the largest [A] *)
    Dips : UDINT;
    Swells : UDINT;
    Interruptions : UDINT;
    Log : ARRAY[1..6] OF STRING[60];(* the latest events, the newest first *)
    ClearLog : BOOL;                (* from the HMI *)
    UtcOffsetMinutes : INT;         (* added to UTC in the list, 60 in Norway in winter *)
    StateText : STRING[40];
    Seen : UDINT;
    Line : STRING[80];
    K : INT;
END_VAR

Voltage := (Power.U1 + Power.U2 + Power.U3) / 3.0;
Current := MAX(MAX(Power.I1, Power.I2), Power.I3);
Energy(PowerKW := Power.ActiveKW, Reset := ResetHighest);

Bank(Automatic := Compensate, ReactiveKvar := Power.ReactiveKvar, VoltageOK := EventKind <> 3);
CapacitorSteps := Bank.Steps;

IF EventsDone <> Seen THEN
    Seen := EventsDone;
    CASE LastKind OF
        1:
            Dips := Dips + 1;
            Line := 'Dip to ';
        2:
            Swells := Swells + 1;
            Line := 'Swell to ';
        3:
            Interruptions := Interruptions + 1;
            Line := 'Interruption, ';
    END_CASE;
    IF LastKind <> 3 THEN
        Line := CONCAT(Line, DINT_TO_STRING(REAL_TO_DINT(LastLevel)), ' %, ');
    END_IF;
    Line := CONCAT(Line, DINT_TO_STRING(TIME_TO_DINT(LastDuration)), ' ms');
    Line := CONCAT(FC_ClockText(UTC_SECONDS() + INT_TO_LINT(UtcOffsetMinutes) * 60), '  ', Line);
    FOR K := 6 TO 2 BY -1 DO
        Log[K] := Log[K - 1];
    END_FOR;
    Log[1] := Line;
END_IF;
IF ClearLog THEN
    FOR K := 1 TO 6 DO
        Log[K] := '';
    END_FOR;
    Dips := 0;
    Swells := 0;
    Interruptions := 0;
END_IF;

CASE EventKind OF
    1: StateText := 'Voltage dip';
    2: StateText := 'Voltage swell';
    3: StateText := 'No voltage';
ELSE
    IF Power.ActiveKW < -0.5 THEN
        StateText := 'Delivers to the network';
    ELSE
        StateText := 'Supplied from the network';
    END_IF;
END_CASE;
END_PROGRAM
