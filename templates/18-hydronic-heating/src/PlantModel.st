(* The boiler room, the building and the people, simulated: 100 ms. With a real plant this program goes,
   and another one fills Water, the measurements of the circuits and Hour. *)
PROGRAM PlantModel
VAR
    HeatPump : FB_HeatPumpModel;
    Buffer : FB_TankModel;
    HotTank : FB_TankModel;
    RadiatorSide : FB_CircuitModel;
    FloorSide : FB_CircuitModel;
    OldFlats : FB_RoomModel;
    NewFlats : FB_RoomModel;
    Outdoor : LREAL := -6.0;
    Filled : LREAL := 1.5;          (* the pressure at 20 °C [bar] *)
    Brine : LREAL := 2.0;
    Seen : UDINT;
    Hours : LREAL;                  (* of the plant, in this scan *)
    ToTank : REAL;                  (* [m³/h] *)
    Back : REAL;                    (* water from the circuits [°C] *)
    Drawn : REAL;                   (* [m³/h] *)
    Taps : REAL;                    (* [m³/h] *)
    OthersKW : REAL;
    H : REAL;
END_VAR
VAR CONSTANT
    CYCLE : TIME := T#100ms;
    COLD : REAL := 6.0;             (* water from the street [°C] *)
    DAILY : REAL := 1.9;            (* hot water for 16 flats, at 51 °C [m³] *)
END_VAR

(* The clock and the weather. *)
PlantSeconds := 0.1 * LIMIT(0.0, Scene.TimeFactor, 240.0);
Hours := REAL_TO_LREAL(PlantSeconds) / 3600.0;
Hour := Hour + Hours;
IF Hour >= 24.0 THEN
    Hour := Hour - 24.0;
END_IF;
NewStart := Scene.NewDay <> Seen;
IF NewStart THEN
    Seen := Scene.NewDay;
    Hour := REAL_TO_LREAL(Scene.StartHour);
END_IF;
H := LREAL_TO_REAL(Hour);
IF NewStart THEN
    Outdoor := REAL_TO_LREAL(Scene.OutdoorMean + Scene.OutdoorSwing * COS(0.2618 * (H - 15.0)));
ELSE
    Outdoor := Outdoor + (REAL_TO_LREAL(Scene.OutdoorMean + Scene.OutdoorSwing * COS(0.2618 * (H - 15.0))) - Outdoor) * Hours;
END_IF;
Water.T_Out := SEL(Scene.SensorBroken, LREAL_TO_REAL(Outdoor), -60.0);

(* The heat pump, into one tank or the other. *)
HeatPump(On := Cmd.Compressor AND NOT Scene.HeatPumpFault, T_In := SEL(Cmd.ToHotWater, Water.T_Bottom, Water.T_HotBottom + 2.0),
    T_Brine := Water.T_Brine, CycleTime := CYCLE);
Water.HpAlarm := Scene.HeatPumpFault;
Water.HpHeatKW := HeatPump.HeatKW;
Water.HpPowerKW := HeatPump.PowerKW + SEL(Cmd.SourcePumps, 0.0, 0.6);
Water.T_HpIn := SEL(Cmd.ToHotWater, Water.T_Bottom, Water.T_HotBottom + 2.0);
Water.T_HpOut := HeatPump.T_Leaving;
Brine := Brine + (3.0 - 0.12 * REAL_TO_LREAL(HeatPump.HeatKW) - Brine) * Hours / 5.0;
Water.T_Brine := LREAL_TO_REAL(Brine);
Water.BoilerKW := 10.0 * INT_TO_REAL(Cmd.BoilerSteps);
Water.HeaterKW := SEL(Cmd.HotWaterHeater, 0.0, 18.0);

(* The circuits take water from the top of the buffer tank and give it back to the bottom. *)
Water.PumpAFault := Scene.PumpAFault;
RadiatorSide(T_Supply := Water.T_Top, Valve := Radiators.Valve, PumpOn := Cmd.RadiatorPumpA AND NOT Scene.PumpAFault OR Cmd.RadiatorPumpB,
    Speed := Radiators.Speed, T_Room := Radiators.T_Room, CycleTime := CYCLE);
FloorSide(T_Supply := Water.T_Top, Valve := SEL(Scene.FloorValveStuck, FloorHeat.Valve, 100.0), PumpOn := Cmd.FloorPump,
    Speed := FloorHeat.Speed, T_Room := FloorHeat.T_Room, DesignKW := 18.5, DesignFlow := 35.0, DesignReturn := 30.0,
    Exponent := 1.1, CycleTime := CYCLE);
Radiators.T_Flow := RadiatorSide.T_Flow;
Radiators.T_Return := RadiatorSide.T_Return;
Radiators.Flow := RadiatorSide.Flow;
Radiators.HeatKW := RadiatorSide.HeatKW;
FloorHeat.T_Flow := FloorSide.T_Flow;
FloorHeat.T_Return := FloorSide.T_Return;
FloorHeat.Flow := FloorSide.Flow;
FloorHeat.HeatKW := FloorSide.HeatKW;
Drawn := RadiatorSide.FromTank + FloorSide.FromTank;
Back := (RadiatorSide.FromTank * RadiatorSide.T_Return + FloorSide.FromTank * FloorSide.T_Return + 0.001 * Water.T_Bottom) / (Drawn + 0.001);
ToTank := SEL(Cmd.SourcePumps AND NOT Cmd.ToHotWater, 0.0, 5.0);
Buffer(Seconds := PlantSeconds, Litres := 1500.0, ChargeFlow := ToTank, T_Charge := HeatPump.T_Leaving,
    DrawFlow := Drawn, T_Back := Back, TopKW := Water.BoilerKW - 0.2, T_Start := 42.0);
Water.T_Top := Buffer.T_Top;
Water.T_Bottom := Buffer.T_Bottom;

(* Hot water: a colder tank gives more litres for the same shower. *)
Taps := DAILY * FC_Taps(H) * (51.0 - COLD) / MAX(Water.T_HotTop - COLD, 20.0);
Water.HotWaterKW := 1.163 * Taps * (Water.T_HotTop - COLD);
HotTank(Seconds := PlantSeconds, Litres := 2000.0, DrawFlow := Taps, T_Back := COLD, TopKW := -1.2,
    BottomKW := Water.HeaterKW + SEL(Cmd.ToHotWater, 0.0, HeatPump.HeatKW), T_Start := 53.0);
Water.T_HotTop := HotTank.T_Top;
Water.T_HotBottom := HotTank.T_Bottom;

(* The rooms. *)
OldFlats(Seconds := PlantSeconds, HeatKW := Radiators.HeatKW, T_Out := LREAL_TO_REAL(Outdoor), Loss := 0.65, GainKW := 3.0);
NewFlats(Seconds := PlantSeconds, HeatKW := FloorHeat.HeatKW, T_Out := LREAL_TO_REAL(Outdoor), Loss := 0.45, GainKW := 2.0);
Radiators.T_Room := OldFlats.T;
FloorHeat.T_Room := NewFlats.T;

(* The pressure follows the temperature of the water, and the leak. *)
Filled := MAX(Filled - REAL_TO_LREAL(Scene.Leak) * Hours, 0.0);
IF Refill THEN
    Filled := MIN(Filled + 0.008, 1.5);
END_IF;
Water.Pressure := MAX(LREAL_TO_REAL(Filled) + 0.008 * ((Water.T_Top + Water.T_Bottom) / 2.0 - 20.0), 0.0);

(* The main meter. The cars charge from 17 to 23. *)
OthersKW := 6.0;
IF H >= 6.5 AND H < 9.0 OR H >= 16.0 AND H < 22.0 THEN
    OthersKW := 11.0;
END_IF;
IF H >= 17.0 AND H < 23.0 THEN
    OthersKW := OthersKW + Scene.CarsKW;
END_IF;
Water.GridKW := OthersKW + Water.HpPowerKW + Water.BoilerKW + Water.HeaterKW;
END_PROGRAM
