(* Procerion brewing template / MIT
   A home brewery: the brew day (mash tun, boil kettle, pump, chiller) and the fermenter.
   Simulation is on: a model of the brewery gives the temperatures, and the outputs stay off,
   so the project runs with Simulate in Studio and needs no hardware. With a real brewery,
   set Simulation to FALSE and check the I/O addresses below against your modules
   (temperatures as 0.1 degree per count, as from a PT100 module). *)
PROGRAM Main
VAR
    Simulation : BOOL := TRUE;
    (* Time in the simulated brewery runs this many times faster, and in the fermenter:
       1440 is one day a minute. *)
    SimulationSpeed : REAL := 30.0;
    FermenterSpeed : REAL := 1440.0;
    Brewday : FB_Brewday;
    Fermentation : FB_Fermentation;
    Plant : FB_BrewPlantSim;
    (* The measured values, from the I/O or from the model. *)
    MashTemp : REAL;
    KettleTemp : REAL;
    FermenterTemp : REAL;
    KettleVolume : REAL;
    Gravity : REAL;
    (* For the HMI: the vessels' levels in % and the temperature of the step now. *)
    MashLevel : REAL;
    KettleLevel : REAL;
    ActiveTemp : REAL;
    (* The brew in the fermenter. *)
    BatchName : STRING[32] := 'Dry Stout';
    BatchNumber : INT := 1;
END_VAR
VAR
    (* I/O of a real brewery. *)
    MashTempInput AT %IW0 : INT;
    KettleTempInput AT %IW1 : INT;
    FermenterTempInput AT %IW2 : INT;
    MashHeaterOutput AT %QX0.0 : BOOL;
    KettleHeaterOutput AT %QX0.1 : BOOL;
    PumpOutput AT %QX0.2 : BOOL;
    ChillValveOutput AT %QX0.3 : BOOL;
    FermenterCoolingOutput AT %QX0.4 : BOOL;
    FermenterHeatingOutput AT %QX0.5 : BOOL;
END_VAR

(* The measured values. *)
IF Simulation THEN
    MashTemp := Plant.MashTemperature;
    KettleTemp := Plant.KettleTemperature;
    FermenterTemp := Plant.FermenterTemperature;
    KettleVolume := Plant.KettleVolume;
    Gravity := Plant.Gravity;
ELSE
    MashTemp := INT_TO_REAL(MashTempInput) / 10.0;
    KettleTemp := INT_TO_REAL(KettleTempInput) / 10.0;
    FermenterTemp := INT_TO_REAL(FermenterTempInput) / 10.0;
END_IF;

Brewday(CycleTime := T#100ms, Speed := SEL(Simulation, 1.0, SimulationSpeed),
        MashTemperature := MashTemp, KettleTemperature := KettleTemp);

(* The mash tun and the kettle hold 35 litres. *)
IF Simulation THEN
    MashLevel := Plant.MashVolume / 35.0 * 100.0;
    KettleLevel := Plant.KettleVolume / 35.0 * 100.0;
END_IF;
ActiveTemp := SEL(Brewday.Step >= 8, MashTemp, KettleTemp);

(* The fermentation starts when the wort is in the fermenter. *)
IF Brewday.Transferred THEN
    Fermentation.Start := TRUE;
    BatchNumber := BatchNumber + 1;
END_IF;
Fermentation(CycleTime := T#100ms, Speed := SEL(Simulation, 1.0, FermenterSpeed),
             Temperature := FermenterTemp);

IF Simulation THEN
    Plant(CycleTime := T#100ms, Speed := SimulationSpeed, FermenterSpeed := FermenterSpeed,
          MashPower := Brewday.MashPower, KettlePower := Brewday.KettlePower,
          Lautering := Brewday.PhaseLauter AND Brewday.Pump, ChillValve := Brewday.ChillValve,
          Transferred := Brewday.Transferred,
          FermenterCooling := Fermentation.Cooling, FermenterHeating := Fermentation.Heating,
          FermentationPhase := Fermentation.Phase);
END_IF;

(* The outputs, only to a real brewery. *)
MashHeaterOutput := NOT Simulation AND Brewday.MashHeater;
KettleHeaterOutput := NOT Simulation AND Brewday.KettleHeater;
PumpOutput := NOT Simulation AND Brewday.Pump;
ChillValveOutput := NOT Simulation AND Brewday.ChillValve;
FermenterCoolingOutput := NOT Simulation AND Fermentation.Cooling;
FermenterHeatingOutput := NOT Simulation AND Fermentation.Heating;
END_PROGRAM
