(* Procerion brewing template / MIT
   The brew day as a sequence: strike water, mash in, up to three mash rests, mash out,
   lauter, boil with hop additions, chill and transfer. The operator starts, holds, skips a
   step, aborts and confirms the manual steps from the HMI; the commands are cleared here
   when they have been taken.

   Steps: 0 Ready, 1 Strike water, 2 Mash in, 3-5 Mash rest 1-3, 6 Mash out, 7 Lauter,
   8 Heat to boil, 9 Boil, 10 Chill, 11 Transfer, 12 Done.
   A rest with time 0 is left out. A rest's time runs while the mash is within 1 degree of
   its temperature. Hold stops the step's time and keeps the temperatures. *)
FUNCTION_BLOCK FB_Brewday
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
    Elapsed : REAL;
    Counted : REAL;
    StartTemp : REAL;
    Target : REAL;
    Duration : REAL;
    Entered : BOOL;
    HopsDone : INT;
    BoilLeft : REAL;
    NewStep : INT;
END_VAR

Seconds := TIME_TO_REAL(CycleTime) / 1000.0 * Speed;
Transferred := FALSE;

(* Commands. *)
IF Abort THEN
    Abort := FALSE;
    Step := 0;
    Running := FALSE;
    Holding := FALSE;
    Entered := FALSE;
END_IF;
IF Start THEN
    Start := FALSE;
    IF NOT Running THEN
        Running := TRUE;
        Holding := FALSE;
        Step := 1;
        Entered := FALSE;
    ELSIF Holding THEN
        Holding := FALSE;
    END_IF;
END_IF;
IF Hold THEN
    Hold := FALSE;
    IF Running THEN
        Holding := NOT Holding;
    END_IF;
END_IF;
NewStep := Step;
IF Next THEN
    Next := FALSE;
    IF Running THEN
        NewStep := Step + 1;
    END_IF;
END_IF;

(* A new step starts its time and remembers where the temperature began. *)
IF NOT Entered THEN
    Entered := TRUE;
    Elapsed := 0.0;
    Counted := 0.0;
    HopsDone := 0;
    StartTemp := MashTemperature;
    IF Step >= 8 THEN
        StartTemp := KettleTemperature;
    END_IF;
END_IF;
IF Running AND NOT Holding THEN
    Elapsed := Elapsed + Seconds;
END_IF;

Waiting := FALSE;
HopAlert := FALSE;
Pump := FALSE;
ChillValve := FALSE;
MashSetpoint := 0.0;
KettleSetpoint := 0.0;
Target := 0.0;
Duration := 0.0;
Progress := 0.0;

CASE Step OF
    0:
        StepName := 'Ready';
        Message := 'Press Start to begin the brew day';
        NextTarget := CONCAT('Strike water ', FC_Temp(StrikeTemp));
        Running := FALSE;

    1:
        StepName := 'Strike water';
        Message := 'Heating the strike water';
        MashSetpoint := StrikeTemp;
        Target := StrikeTemp;
        Pump := TRUE;
        NextTarget := 'Mash in: add the grain';
        IF MashTemperature >= StrikeTemp - 0.3 THEN
            NewStep := 2;
        END_IF;

    2:
        StepName := 'Mash in';
        Message := 'Add the grain, then confirm';
        MashSetpoint := StrikeTemp;
        Waiting := TRUE;
        Progress := 100.0;
        NextTarget := CONCAT('Mash rest ', FC_Temp(Rest1Temp));
        IF Confirm THEN
            NewStep := 3;
        END_IF;

    3, 4, 5:
        IF Step = 3 THEN
            Target := Rest1Temp;
            Duration := TIME_TO_REAL(Rest1Time) / 1000.0;
            StepName := 'Mash rest 1';
        ELSIF Step = 4 THEN
            Target := Rest2Temp;
            Duration := TIME_TO_REAL(Rest2Time) / 1000.0;
            StepName := 'Mash rest 2';
        ELSE
            Target := Rest3Temp;
            Duration := TIME_TO_REAL(Rest3Time) / 1000.0;
            StepName := 'Mash rest 3';
        END_IF;
        IF Duration <= 0.0 THEN
            NewStep := Step + 1;
        ELSE
            MashSetpoint := Target;
            Pump := TRUE;
            Message := 'Mash rest';
            IF ABS(MashTemperature - Target) <= 1.0 AND Running AND NOT Holding THEN
                Counted := Counted + Seconds;
            ELSIF MashTemperature < Target - 1.0 THEN
                Message := 'Heating to the rest';
            END_IF;
            Progress := Counted / Duration * 100.0;
            NextTarget := CONCAT('Mash out ', FC_Temp(MashOutTemp));
            IF Counted >= Duration THEN
                NewStep := Step + 1;
            END_IF;
        END_IF;

    6:
        StepName := 'Mash out';
        Message := 'Mash out';
        Target := MashOutTemp;
        Duration := TIME_TO_REAL(MashOutTime) / 1000.0;
        MashSetpoint := MashOutTemp;
        Pump := TRUE;
        IF MashTemperature >= MashOutTemp - 1.0 AND Running AND NOT Holding THEN
            Counted := Counted + Seconds;
        END_IF;
        IF Duration > 0.0 THEN
            Progress := Counted / Duration * 100.0;
        END_IF;
        NextTarget := 'Lauter to the kettle';
        IF Counted >= Duration THEN
            NewStep := 7;
        END_IF;

    7:
        StepName := 'Lauter';
        Message := 'Sparge and run off to the kettle, then confirm';
        Pump := TRUE;
        Waiting := TRUE;
        Progress := 100.0;
        NextTarget := 'Heat to boil';
        IF Confirm THEN
            NewStep := 8;
        END_IF;

    8:
        StepName := 'Heat to boil';
        Message := 'Heating the wort to the boil';
        KettleSetpoint := 100.0;
        Target := 99.0;
        NextTarget := CONCAT('Boil ', DINT_TO_STRING(TIME_TO_DINT(BoilTime) / 60000));
        NextTarget := CONCAT(NextTarget, ' min');
        IF KettleTemperature >= 99.0 THEN
            NewStep := 9;
        END_IF;

    9:
        StepName := 'Boil';
        Message := 'Boiling';
        KettleSetpoint := 100.0;
        Duration := TIME_TO_REAL(BoilTime) / 1000.0;
        IF Running AND NOT Holding THEN
            Counted := Counted + Seconds;
        END_IF;
        BoilLeft := Duration - Counted;
        (* A hop addition is due when the boil has this much left. *)
        IF HopsDone = 0 AND Hop1At > T#0s AND BoilLeft <= TIME_TO_REAL(Hop1At) / 1000.0 THEN
            HopAlert := TRUE;
            HopNumber := 1;
        ELSIF HopsDone <= 1 AND Hop2At > T#0s AND BoilLeft <= TIME_TO_REAL(Hop2At) / 1000.0 THEN
            HopAlert := TRUE;
            HopNumber := 2;
        ELSIF HopsDone <= 2 AND Hop3At > T#0s AND BoilLeft <= TIME_TO_REAL(Hop3At) / 1000.0 THEN
            HopAlert := TRUE;
            HopNumber := 3;
        END_IF;
        IF HopAlert THEN
            Waiting := TRUE;
            Message := CONCAT('Add hop addition ', INT_TO_STRING(HopNumber));
            Message := CONCAT(Message, ', then confirm');
            IF Confirm THEN
                HopsDone := HopNumber;
            END_IF;
        END_IF;
        IF Duration > 0.0 THEN
            Progress := Counted / Duration * 100.0;
        END_IF;
        NextTarget := CONCAT('Chill to ', FC_Temp(ChillTemp));
        IF Counted >= Duration AND NOT HopAlert THEN
            NewStep := 10;
        END_IF;

    10:
        StepName := 'Chill';
        Message := 'Chilling the wort';
        ChillValve := Running AND NOT Holding;
        Pump := ChillValve;
        Target := ChillTemp;
        IF StartTemp > ChillTemp THEN
            Progress := (StartTemp - KettleTemperature) / (StartTemp - ChillTemp) * 100.0;
        END_IF;
        NextTarget := 'Transfer to the fermenter';
        IF KettleTemperature <= ChillTemp THEN
            NewStep := 11;
        END_IF;

    11:
        StepName := 'Transfer';
        Message := 'Transfer to the fermenter and pitch the yeast, then confirm';
        Waiting := TRUE;
        Progress := 100.0;
        NextTarget := 'Fermentation';
        IF Confirm THEN
            Transferred := TRUE;
            NewStep := 12;
        END_IF;

    12:
        StepName := 'Done';
        Message := 'Brew day complete; fermentation has started';
        Progress := 100.0;
        NextTarget := 'Clean up';
        Running := FALSE;
END_CASE;
Confirm := FALSE;

(* Heating steps show how far the temperature has come. *)
IF Duration <= 0.0 AND Target > 0.0 AND Step <> 10 THEN
    IF Step >= 8 THEN
        IF Target > StartTemp THEN
            Progress := (KettleTemperature - StartTemp) / (Target - StartTemp) * 100.0;
        END_IF;
    ELSIF Target > StartTemp THEN
        Progress := (MashTemperature - StartTemp) / (Target - StartTemp) * 100.0;
    END_IF;
END_IF;
Progress := LIMIT(0.0, Progress, 100.0);

IF NewStep <> Step THEN
    Step := NewStep;
    Entered := FALSE;
END_IF;

StepElapsed := REAL_TO_TIME(Elapsed * 1000.0);
StepRemaining := T#0s;
IF Duration > 0.0 THEN
    StepRemaining := REAL_TO_TIME(MAX(Duration - Counted, 0.0) * 1000.0);
END_IF;
StepClock := FC_Clock(StepElapsed);
RemainingClock := FC_Clock(StepRemaining);
IF Holding THEN
    Message := 'On hold: press Hold again or Start to go on';
END_IF;

PhaseMash := Step >= 1 AND Step <= 6;
PhaseLauter := Step = 7;
PhaseBoil := Step = 8 OR Step = 9;
PhaseChill := Step >= 10 AND Step <= 11;

(* The heaters: the mash tun's while there is a mash setpoint, the kettle's at a rolling boil
   with the boil power once it boils. *)
MashControl(Enable := Running AND MashSetpoint > 0.0, Temperature := MashTemperature, Setpoint := MashSetpoint,
            CycleTime := CycleTime, Speed := Speed);
MashHeater := MashControl.Heater;
MashPower := MashControl.Power;
KettleControl(Enable := Running AND KettleSetpoint > 0.0, Temperature := KettleTemperature, Setpoint := KettleSetpoint + 2.0,
              MaxPower := SEL(Step = 9, 100.0, BoilPower), CycleTime := CycleTime, Speed := Speed);
KettleHeater := KettleControl.Heater;
KettlePower := KettleControl.Power;
END_FUNCTION_BLOCK
