(* Counts energy each way, and finds the highest average power of a period: what the network
   tariff is worked out from. *)
FUNCTION_BLOCK FB_EnergyMeter
VAR_INPUT
    PowerKW : REAL;                 (* positive from the network *)
    CycleSeconds : REAL := 0.1;
    PeriodSeconds : REAL := 3600.0; (* one hour *)
    Reset : BOOL;                   (* a rising edge starts the highest average again *)
END_VAR
VAR_OUTPUT
    BoughtKWh : LREAL;
    SoldKWh : LREAL;
    AverageKW : REAL;               (* of the period so far *)
    HighestKW : REAL;               (* the highest whole period *)
END_VAR
VAR
    Sum : LREAL;
    Seconds : LREAL;
    Edge : R_TRIG;
END_VAR
IF PowerKW >= 0.0 THEN
    BoughtKWh := BoughtKWh + PowerKW * CycleSeconds / 3600.0;
ELSE
    SoldKWh := SoldKWh - PowerKW * CycleSeconds / 3600.0;
END_IF;
Sum := Sum + PowerKW * CycleSeconds;
Seconds := Seconds + CycleSeconds;
AverageKW := LREAL_TO_REAL(Sum / Seconds);
IF Seconds >= PeriodSeconds - 0.5 * CycleSeconds THEN
    HighestKW := MAX(HighestKW, AverageKW);
    Sum := 0.0;
    Seconds := 0.0;
END_IF;
Edge(CLK := Reset);
IF Edge.Q THEN HighestKW := 0.0; END_IF;
END_FUNCTION_BLOCK
