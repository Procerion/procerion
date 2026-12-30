(* Model: heat recovery wheel, heating coil with water, and cooling coil. *)
FUNCTION_BLOCK FB_UnitModel
VAR_INPUT
    T_Out : REAL;                   (* [°C] *)
    X_Out : REAL;                   (* water content [g/kg] *)
    T_Ext : REAL;
    X_Ext : REAL;
    FlowSupply : REAL;              (* [m³/h] *)
    FlowExtract : REAL;             (* [m³/h] *)
    Wheel : REAL;                   (* [%] *)
    HeatingValve : REAL;            (* [%] *)
    CoolingValve : REAL;            (* [%] *)
    NoHotWater : BOOL;
    HeatMax : REAL := 60.0;         (* [kW] *)
    CoolMax : REAL := 85.0;         (* [kW] *)
    CycleTime : TIME := T#100ms;
END_VAR
VAR_OUTPUT
    T_Rec : REAL := 15.0;
    X_Rec : REAL;
    T_Sup : REAL := 19.0;
    X_Sup : REAL;
    T_Exh : REAL := 5.0;
    T_Water : REAL := 30.0;         (* leaving the heating coil *)
    HeatKW : REAL;
    CoolKW : REAL;
END_VAR
VAR
    Dt : REAL;
    Turning : REAL := 1.0;          (* the wheel's own speed, 0 to 1 *)
    Share : REAL;                   (* of the difference, given to the supply air *)
    Carried : REAL;                 (* kW per K in the supply air *)
    Balance : REAL;
    T_Hot : REAL := 60.0;           (* the water to the coil *)
    Before : REAL;
    Goal : REAL;
END_VAR
Dt := TIME_TO_REAL(CycleTime) / 1000.0;
Turning := Turning + (LIMIT(0.0, Wheel, 100.0) / 100.0 - Turning) * MIN(Dt / 5.0, 1.0);
IF NoHotWater THEN
    T_Hot := T_Hot + (5.0 - T_Hot) * MIN(Dt / 30.0, 1.0);
ELSE
    T_Hot := T_Hot + (60.0 - T_Hot) * MIN(Dt / 20.0, 1.0);
END_IF;

IF FlowSupply > 300.0 THEN
    Carried := 0.000335 * FlowSupply;
    Balance := LIMIT(0.0, FlowExtract / FlowSupply, 1.2);
    (* Slow air has more time in the wheel, and a slow wheel carries less. *)
    Share := MIN((0.90 - 0.10 * FlowSupply / 10800.0) * Turning * (1.6 - 0.6 * Turning), Balance);
    Before := T_Out + Share * (T_Ext - T_Out);
    T_Rec := T_Rec + (Before - T_Rec) * MIN(Dt / 8.0, 1.0);
    X_Rec := X_Out + 0.6 * Share * (X_Ext - X_Out);
    Goal := T_Ext - (T_Rec - T_Out) / MAX(Balance, 0.3);
    T_Exh := T_Exh + (Goal - T_Exh) * MIN(Dt / 8.0, 1.0);

    HeatKW := MAX(HeatMax * LIMIT(0.0, HeatingValve, 100.0) / 100.0 * (T_Hot - T_Rec) / 45.0, 0.0);
    HeatKW := MIN(HeatKW, Carried * MAX(T_Hot - 5.0 - T_Rec, 0.0));
    CoolKW := MIN(CoolMax * LIMIT(0.0, CoolingValve, 100.0) / 100.0, Carried * 1.4 * MAX(T_Rec - 9.0, 0.0));
    Before := T_Rec + HeatKW / Carried;
    (* Some of the cooling takes water out of humid air instead of making it colder. *)
    IF X_Rec > 8.0 THEN
        Goal := Before - 0.72 * CoolKW / Carried;
    ELSE
        Goal := Before - CoolKW / Carried;
    END_IF;
    T_Sup := T_Sup + (Goal - T_Sup) * MIN(Dt / 12.0, 1.0);
    X_Sup := MIN(X_Rec, FC_WaterContent(T_Sup, 96.0));
    Goal := T_Rec + (T_Hot - T_Rec) * (0.22 + 0.55 * HeatingValve / 100.0);
ELSE
    (* Still air: the unit stands in a room, but the outdoor damper is never quite tight. *)
    HeatKW := 0.0;
    CoolKW := 0.0;
    Before := MIN(18.5, T_Out + 24.0);
    T_Rec := T_Rec + (Before - T_Rec) * MIN(Dt / 120.0, 1.0);
    T_Sup := T_Sup + (18.0 - T_Sup) * MIN(Dt / 120.0, 1.0);
    T_Exh := T_Exh + (Before - T_Exh) * MIN(Dt / 120.0, 1.0);
    X_Rec := MIN(X_Ext, FC_WaterContent(T_Rec, 95.0));
    X_Sup := MIN(X_Ext, FC_WaterContent(T_Sup, 95.0));
    Goal := Before + (T_Hot - Before) * LIMIT(0.0, HeatingValve, 100.0) / 100.0;
END_IF;
T_Water := T_Water + (Goal - T_Water) * MIN(Dt / 10.0, 1.0);
END_FUNCTION_BLOCK
