(* Supervision, every second: when the unit runs, the supply temperature, energy and key figures. *)
PROGRAM Main
VAR
    Manual : BOOL;                  (* runs whatever the clock says *)
    StartAt : REAL := 6.5;          (* [h] *)
    StopAt : REAL := 16.5;          (* [h] *)
    WinterSupply : REAL := 20.0;    (* supply air when it is -10 °C or colder outside *)
    SummerSupply : REAL := 17.0;    (* supply air when it is 20 °C or warmer *)
    AllowNightCooling : BOOL := TRUE;
    Cold : FB_Split;
    Hours : LREAL;
    ResetEnergy : BOOL;             (* from the HMI *)
    ClockText : STRING[8];
    I : INT;
END_VAR
VAR_TEMP
    H : REAL;
    Flow : REAL;
END_VAR
H := LREAL_TO_REAL(Hour);
Order.Occupied := H >= StartAt AND H < StopAt;
(* Cool the walls at night when the day was warm, but not below 20 °C. *)
IF NOT AllowNightCooling OR Order.Occupied OR Manual OR H > 12.0 AND H < 22.0 THEN
    Order.NightCooling := FALSE;
ELSIF Air.T_Ext > 22.5 AND Air.T_Out < Air.T_Ext - 4.0 AND Air.T_Out > 10.0 THEN
    Order.NightCooling := TRUE;
ELSIF Air.T_Ext < 20.5 OR Air.T_Out > Air.T_Ext - 2.0 THEN
    Order.NightCooling := FALSE;
END_IF;
Order.Start := Order.Occupied OR Order.NightCooling OR Manual;
Cold(X := Air.T_Out, From0 := 20.0, At100 := -10.0);
IF Order.NightCooling THEN
    Order.SupplyTemperature := 14.0;
ELSE
    Order.SupplyTemperature := SummerSupply + Cold.Y / 100.0 * (WinterSupply - SummerSupply);
END_IF;

(* Key figures, only with air through the unit. *)
Figures.FanKW := Air.P_Sup + Air.P_Ext;
Flow := MAX(Air.V_Sup, Air.V_Ext);
IF Unit.Running AND Air.V_Sup > 1000.0 THEN
    Figures.SFP := Figures.FanKW / (Flow / 3600.0);
    Figures.FilterShare := Air.dP_Out / (9.0 * (Air.V_Sup / 3600.0) * (Air.V_Sup / 3600.0));
    Figures.RecoveredKW := 0.000335 * Air.V_Sup * (Air.T_Rec - Air.T_Out);
    IF Air.T_Ext - Air.T_Out > 5.0 THEN
        Figures.Efficiency := 100.0 * (Air.T_Rec - Air.T_Out) / (Air.T_Ext - Air.T_Out);
    END_IF;
ELSE
    Figures.SFP := 0.0;
    Figures.RecoveredKW := 0.0;
    Figures.Efficiency := 0.0;
END_IF;
Figures.HighestCO2 := 0.0;
FOR I := 1 TO 4 DO
    Figures.HighestCO2 := MAX(Figures.HighestCO2, Zones[I].CO2);
END_FOR;

(* The energy of the plant's own day, which may go faster than the clock on the wall. *)
Hours := REAL_TO_LREAL(Scene.TimeFactor) / 3600.0;
IF ResetEnergy THEN
    Figures.RecoveredKWh := 0.0;
    Figures.HeatKWh := 0.0;
    Figures.CoolKWh := 0.0;
    Figures.FanKWh := 0.0;
END_IF;
Figures.RecoveredKWh := Figures.RecoveredKWh + Figures.RecoveredKW * Hours;
Figures.HeatKWh := Figures.HeatKWh + Air.HeatKW * Hours;
Figures.CoolKWh := Figures.CoolKWh + Air.CoolKW * Hours;
Figures.FanKWh := Figures.FanKWh + Figures.FanKW * Hours;
ClockText := FC_HourText(H);
END_PROGRAM
