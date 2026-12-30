(* Runs every millisecond: the waves, the values over ten periods, and the voltage events. *)
PROGRAM Measurement
VAR
    Simulation : BOOL := TRUE;      (* the waves come from the model *)
    (* With real inputs: turn Simulation off, and fill the waves from the measuring modules here. *)
    UL1 : REAL;                     (* the waves, as the scope records them [V] *)
    UL2 : REAL;
    UL3 : REAL;
    IL1 : REAL;                     (* [A] *)
    IL2 : REAL;
    IL3 : REAL;
    RmsL1 : FB_PeriodRms;
    RmsL2 : FB_PeriodRms;
    RmsL3 : FB_PeriodRms;
    Lowest : REAL;                  (* the lowest RMS of the last period [%] *)
    Model : FB_GridModel;
    Meter : FB_PowerMeter;
    Events : FB_VoltageEvents;
    Filled : INT;
END_VAR

IF Simulation THEN
    Model(Plant := Plant, CapacitorSteps := CapacitorSteps);
    UL1 := Model.UL1;
    UL2 := Model.UL2;
    UL3 := Model.UL3;
    IL1 := Model.IL1;
    IL2 := Model.IL2;
    IL3 := Model.IL3;
END_IF;

RmsL1(X := UL1);
RmsL2(X := UL2);
RmsL3(X := UL3);
IF Filled < 40 THEN Filled := Filled + 1; END_IF;
Events(U1 := RmsL1.Rms, U2 := RmsL2.Rms, U3 := RmsL3.Rms, Ready := Filled >= 40);
Meter(UL1 := UL1, UL2 := UL2, UL3 := UL3, IL1 := IL1, IL2 := IL2, IL3 := IL3, Hold := Events.Active OR Filled < 40);
IF Meter.Result.Readings <> Power.Readings THEN
    Power := Meter.Result;
END_IF;
Lowest := MIN(MIN(RmsL1.Rms, RmsL2.Rms), RmsL3.Rms) / 2.3;
EventActive := Events.Active;
EventKind := Events.Kind;
EventLevel := Events.Level;
LastKind := Events.LastKind;
LastLevel := Events.LastLevel;
LastDuration := Events.LastDuration;
EventsDone := Events.Finished;
END_PROGRAM
