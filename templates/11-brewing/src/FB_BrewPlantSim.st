(* Procerion brewing template / MIT
   A simple model of the brewery, so the project runs without hardware (Simulate in Studio):
   a mash tun and a boil kettle with electric heaters, the run-off to the kettle, the boil,
   the chiller and a fermenter with cooling, heating and the heat and gravity of the
   fermentation. Rough numbers for a 20 litre home brewery. *)
FUNCTION_BLOCK FB_BrewPlantSim
VAR_INPUT
    CycleTime : TIME := T#100ms;
    (* Time runs this many times faster in the brewery and in the fermenter. *)
    Speed : REAL := 1.0;
    FermenterSpeed : REAL := 1.0;
    MashPower : REAL;
    KettlePower : REAL;
    Lautering : BOOL;
    ChillValve : BOOL;
    Transferred : BOOL;
    FermenterCooling : BOOL;
    FermenterHeating : BOOL;
    (* The fermentation phase, for its heat and the gravity. *)
    FermentationPhase : INT;
    MashHeaterKw : REAL := 3.0;
    KettleHeaterKw : REAL := 3.5;
    Ambient : REAL := 18.0;
    CoolingWater : REAL := 10.0;
    OriginalGravity : REAL := 1.060;
    FinalGravity : REAL := 1.014;
END_VAR
VAR_OUTPUT
    MashTemperature : REAL := 15.0;
    KettleTemperature : REAL := 15.0;
    FermenterTemperature : REAL := 18.0;
    MashVolume : REAL := 28.0;
    KettleVolume : REAL;
    FermenterVolume : REAL;
    Gravity : REAL := 1.000;
END_VAR
VAR
    Seconds : REAL;
    FermenterSeconds : REAL;
    Flow : REAL;
    Capacity : REAL;
    Activity : REAL;
    FermentedDays : REAL;
END_VAR

Seconds := TIME_TO_REAL(CycleTime) / 1000.0 * Speed;
FermenterSeconds := TIME_TO_REAL(CycleTime) / 1000.0 * FermenterSpeed;

(* Mash tun: water and grain, about 4.2 kJ per litre and degree; it loses 4 W per degree. *)
Capacity := MAX(MashVolume, 2.0) * 4.2;
MashTemperature := MashTemperature + (MashHeaterKw * MashPower / 100.0 - 0.004 * (MashTemperature - Ambient)) / Capacity * Seconds;

(* Run-off: 1.5 litres a minute while lautering, until the mash tun is drained. *)
IF Lautering AND MashVolume > 3.0 THEN
    Flow := MIN(1.5 / 60.0 * Seconds, MashVolume - 3.0);
    IF KettleVolume + Flow > 0.0 THEN
        KettleTemperature := (KettleTemperature * KettleVolume + MashTemperature * Flow) / (KettleVolume + Flow);
    END_IF;
    MashVolume := MashVolume - Flow;
    KettleVolume := KettleVolume + Flow;
END_IF;

(* Kettle: it boils at 100 degrees and boils off 3 litres an hour at full power. *)
Capacity := MAX(KettleVolume, 2.0) * 4.2;
KettleTemperature := KettleTemperature + (KettleHeaterKw * KettlePower / 100.0 - 0.006 * (KettleTemperature - Ambient)) / Capacity * Seconds;
IF KettleTemperature > 100.0 THEN
    KettleTemperature := 100.0;
    KettleVolume := MAX(KettleVolume - 3.0 / 3600.0 * KettlePower / 100.0 * Seconds, 0.0);
END_IF;
(* Chiller: towards the cooling water with a time constant of 6 minutes. *)
IF ChillValve THEN
    KettleTemperature := KettleTemperature - (KettleTemperature - CoolingWater) * MIN(Seconds / 360.0, 1.0);
END_IF;

(* Transfer: the wort goes to the fermenter, and the brewery is filled for the next brew. *)
IF Transferred THEN
    FermenterVolume := KettleVolume;
    FermenterTemperature := KettleTemperature;
    KettleVolume := 0.0;
    KettleTemperature := Ambient;
    MashVolume := 28.0;
    MashTemperature := 15.0;
    Gravity := OriginalGravity;
    FermentedDays := 0.0;
END_IF;

(* Fermenter: towards the room, cooled 4 or heated 2 degrees an hour; active yeast warms it
   up to 1 degree an hour, and the gravity falls along an S-curve over about five days. *)
Activity := 0.0;
IF FermentationPhase >= 2 AND FermentationPhase <= 3 AND FermenterVolume > 0.0 THEN
    FermentedDays := FermentedDays + FermenterSeconds / 86400.0;
    Gravity := FinalGravity + (OriginalGravity - FinalGravity) / (1.0 + EXP(1.6 * (FermentedDays - 2.5)));
    Activity := 4.0 * (Gravity - FinalGravity) / (OriginalGravity - FinalGravity)
                * (1.0 - (Gravity - FinalGravity) / (OriginalGravity - FinalGravity));
END_IF;
FermenterTemperature := FermenterTemperature
    + ((Ambient - FermenterTemperature) * 0.1 + Activity * 1.0
       - SEL(FermenterCooling, 0.0, 4.0) + SEL(FermenterHeating, 0.0, 2.0)) / 3600.0 * FermenterSeconds;
END_FUNCTION_BLOCK
