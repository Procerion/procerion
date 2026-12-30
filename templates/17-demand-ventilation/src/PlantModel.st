(* The building and the air handling unit, simulated: 100 ms. With a real plant this program goes, and
   another one fills Air, the measurements of Zones and Hour. *)
PROGRAM PlantModel
VAR
    SupplyFan : FB_FanModel;
    ExtractFan : FB_FanModel;
    Coils : FB_UnitModel;
    Rooms : ARRAY[1..4] OF FB_ZoneModel;
    Sizes : ARRAY[1..4] OF REAL := [0.105, 0.105, 0.125, 0.045];    (* the dampers, m³/s at 1 Pa *)
    Seats : ARRAY[1..4] OF REAL := [112.0, 112.0, 150.0, 25.0];
    RadiatorKW : ARRAY[1..4] OF REAL := [16.0, 16.0, 14.0, 8.0];
    Openings : REAL;
    Share : REAL;
    T_Mix : REAL := 20.0;           (* the air from all zones *)
    X_Mix : REAL := 4.0;
    X_Out : REAL;
    FlowSum : REAL;
    Position : ARRAY[1..4] OF REAL; (* where the damper motors are [%] *)
    Seen : UDINT;
    Seconds : LREAL;
    Height : REAL;                  (* of the sun, 0 to 1 *)
    I : INT;
END_VAR
VAR CONSTANT
    CYCLE : TIME := T#100ms;
    SMOKE : REAL := 0.25;           (* the extract side in a fire: every damper open *)
END_VAR

(* The clock and the weather. *)
Seconds := 0.1 * REAL_TO_LREAL(LIMIT(0.0, Scene.TimeFactor, 240.0));
Hour := Hour + Seconds / 3600.0;
IF Hour >= 24.0 THEN
    Hour := Hour - 24.0;
END_IF;
IF Scene.NewDay <> Seen THEN
    Seen := Scene.NewDay;
    Hour := REAL_TO_LREAL(Scene.StartHour);
END_IF;
Air.T_Out := Scene.OutdoorMean + Scene.OutdoorSwing * COS(0.2618 * (LREAL_TO_REAL(Hour) - 15.0));
X_Out := MIN(FC_WaterContent(Scene.OutdoorMean, Scene.OutdoorHumidity), FC_WaterContent(Air.T_Out, 100.0));
Height := MAX(0.0, SIN(0.2618 * (LREAL_TO_REAL(Hour) - 6.0)));

(* The dampers and the fans. A damper goes from closed to open in 30 s. *)
Openings := 0.0;
FOR I := 1 TO 4 DO
    Position[I] := Position[I] + LIMIT(-0.33, Zones[I].Damper - Position[I], 0.33);
    Openings := Openings + Sizes[I] * EXPT(MAX(Position[I], 1.0) / 100.0, 1.6);
END_FOR;
IF NOT Unit.DampersOpen THEN
    Openings := 0.002;
END_IF;
SupplyFan(Speed := Cmd.SupplySpeed, Opening := Openings, Dirt := Scene.FilterDirt, CycleTime := CYCLE);
IF Unit.FireMode THEN
    Openings := SMOKE;
END_IF;
ExtractFan(Speed := Cmd.ExtractSpeed, Opening := Openings, Dirt := 0.8 * Scene.FilterDirt,
    FanPressure := 800.0, CycleTime := CYCLE);
Air.V_Sup := SupplyFan.Flow;
Air.P_Sup := SupplyFan.PowerKW;
Air.dP_Out := SupplyFan.FilterDrop;
Air.P_Duct := SupplyFan.DuctPressure;
Air.V_Ext := ExtractFan.Flow;
Air.P_Ext := ExtractFan.PowerKW;
Air.dP_Ext := ExtractFan.FilterDrop;

(* The unit. *)
Coils(T_Out := Air.T_Out, X_Out := X_Out, T_Ext := T_Mix, X_Ext := X_Mix, FlowSupply := Air.V_Sup,
    FlowExtract := Air.V_Ext, Wheel := SEL(Scene.WheelBroken, Cmd.Wheel, 0.0),
    HeatingValve := Cmd.HeatingValve, CoolingValve := Cmd.CoolingValve,
    NoHotWater := Scene.NoHotWater, CycleTime := CYCLE);
Air.T_Rec := Coils.T_Rec;
Air.T_Sup := Coils.T_Sup;
Air.T_Ext := T_Mix;
Air.T_Exh := Coils.T_Exh;
Air.T_Water := Coils.T_Water;
Air.HeatKW := Coils.HeatKW;
Air.CoolKW := Coils.CoolKW;
Air.RH_Out := FC_RelativeHumidity(Air.T_Out, X_Out);
Air.RH_Rec := FC_RelativeHumidity(Air.T_Rec, Coils.X_Rec);
Air.RH_Sup := FC_RelativeHumidity(Air.T_Sup, Coils.X_Sup);
Air.RH_Ext := FC_RelativeHumidity(Air.T_Ext, X_Mix);

(* The zones share the air after their dampers. *)
FlowSum := 0.0;
T_Mix := 0.0;
X_Mix := 0.0;
FOR I := 1 TO 4 DO
    Share := 0.0;
    IF Unit.DampersOpen THEN
        Share := Sizes[I] * EXPT(MAX(Position[I], 1.0) / 100.0, 1.6) * SQRT(Air.P_Duct) * 3600.0;
    END_IF;
    Zones[I].Flow := Share;
    Zones[I].People := Seats[I] * FC_Presence(I, LREAL_TO_REAL(Hour));
    Rooms[I](Seconds := Seconds, Flow := Share, T_Sup := Air.T_Sup, X_Sup := Coils.X_Sup, T_Out := Air.T_Out,
        People := Zones[I].People, SunKW := 5.0 * Scene.Sun * Height,
        RadiatorKW := Zones[I].Radiator / 100.0 * RadiatorKW[I],
        Volume := 7000.0 * Sizes[I], Loss := 3.0 * Sizes[I], Mass := 24.0 * Sizes[I]);
    Zones[I].CO2 := Rooms[I].CO2;
    Zones[I].T_Room := Rooms[I].T;
    FlowSum := FlowSum + Share + 1.0;
    T_Mix := T_Mix + (Share + 1.0) * Rooms[I].T;
    X_Mix := X_Mix + (Share + 1.0) * Rooms[I].X;
END_FOR;
T_Mix := T_Mix / FlowSum;
X_Mix := X_Mix / FlowSum;
END_PROGRAM
