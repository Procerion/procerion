(* Procerion brewing template (SFC) / MIT
   The brew day as a sequential function chart: the same block as FB_Brewday in the
   Home brewery template, drawn as steps and transitions instead of a CASE statement.

   The chart: Ready, then Supervise in parallel with the brew (Mash with strike water,
   mash in, up to three rests and mash out; Lauter; Boil with heating, the boil and its
   hop additions; Chill; Transfer), and Done. Supervise comes last in the step list, so
   its code runs after the steps' code each cycle: it takes the commands from the HMI,
   counts the step's time and runs the heaters. The chart's reset is Abort.

   Steps (Step): 0 Ready, 1 Strike water, 2 Mash in, 3-5 Mash rest 1-3, 6 Mash out,
   7 Lauter, 8 Heat to boil, 9 Boil, 10 Chill, 11 Transfer, 12 Done. *)
VAR_INPUT
    CycleTime : TIME := T#100ms;
    (* Simulation: time runs this many times faster. *)
    Speed : REAL := 1.0;
    MashTemperature : REAL;
    KettleTemperature : REAL;
    (* Commands from the HMI (TRUE once). *)
    Start : BOOL;
    Hold : BOOL;
    Abort : BOOL;
    Next : BOOL;
    Confirm : BOOL;
    (* The recipe: written by the Recipe Manager or the HMI's recipe page. *)
    StrikeTemp : REAL := 71.0;
    Rest1Temp : REAL := 66.0;
    Rest1Time : TIME := T#60m;
    Rest2Temp : REAL := 0.0;
    Rest2Time : TIME := T#0s;
    Rest3Temp : REAL := 0.0;
    Rest3Time : TIME := T#0s;
    MashOutTemp : REAL := 76.0;
    MashOutTime : TIME := T#10m;
    BoilTime : TIME := T#60m;
    (* Hop additions: minutes before the end of the boil; 0 is none. *)
    Hop1At : TIME := T#60m;
    Hop2At : TIME := T#15m;
    Hop3At : TIME := T#0s;
    ChillTemp : REAL := 20.0;
    (* The power the kettle keeps a rolling boil with, in %. *)
    BoilPower : REAL := 70.0;
END_VAR
VAR_OUTPUT
    Step : INT;
    StepName : STRING[24] := 'Ready';
    Running : BOOL;
    Holding : BOOL;
    (* The step waits for the operator to confirm. *)
    Waiting : BOOL;
    Message : STRING[60] := 'Press Start to begin the brew day';
    MashSetpoint : REAL;
    KettleSetpoint : REAL;
    StepElapsed : TIME;
    StepRemaining : TIME;
    StepClock : STRING[12] := '00:00:00';
    RemainingClock : STRING[12] := '00:00:00';
    Progress : REAL;
    NextTarget : STRING[40] := 'Strike water';
    MashHeater : BOOL;
    MashPower : REAL;
    KettleHeater : BOOL;
    KettlePower : REAL;
    Pump : BOOL;
    ChillValve : BOOL;
    (* The phase for the HMI's step list. *)
    PhaseMash : BOOL;
    PhaseLauter : BOOL;
    PhaseBoil : BOOL;
    PhaseChill : BOOL;
    (* A hop addition is due; Confirm when it is in. *)
    HopAlert : BOOL;
    HopNumber : INT;
    (* TRUE for one run when the wort has been transferred. *)
    Transferred : BOOL;
END_VAR
VAR
    MashControl : FB_TempControl;
    KettleControl : FB_TempControl;
    Seconds : REAL;
    (* The step's time, and the time it has counted (at temperature, not on hold). *)
    Elapsed : REAL;
    Counted : REAL;
    StartTemp : REAL;
    Duration : REAL;
    HopsDone : INT;
    HopDue : BOOL;
    BoilLeft : REAL;
    (* Confirm and Next as Supervise took them this cycle, for the transitions. *)
    Confirmed : BOOL;
    Skip : BOOL;
END_VAR
