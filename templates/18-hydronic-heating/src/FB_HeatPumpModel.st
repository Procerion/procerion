(* Model: a brine-to-water heat pump. The warmer the water, the less heat and the more electricity. *)
FUNCTION_BLOCK FB_HeatPumpModel
VAR_INPUT
    On : BOOL;
    T_In : REAL;                    (* water [°C] *)
    T_Brine : REAL;                 (* [°C] *)
    Flow : REAL := 5.0;             (* of the water [m³/h] *)
    NominalKW : REAL := 30.0;       (* brine 0 °C, water 35 °C *)
    CycleTime : TIME := T#100ms;
END_VAR
VAR_OUTPUT
    HeatKW : REAL;
    PowerKW : REAL;
    T_Leaving : REAL;               (* [°C] *)
END_VAR
VAR
    Turning : REAL;                 (* 0 to 1 *)
    Condensing : REAL;
    Evaporating : REAL;
    Full : REAL;
    COP : REAL;
END_VAR
Turning := Turning + (SEL(On, 0.0, 1.0) - Turning) * MIN(TIME_TO_REAL(CycleTime) / 5000.0, 1.0);
Condensing := T_In + 7.0;
Evaporating := T_Brine - 6.0;
Full := NominalKW * (1.0 + 0.028 * T_Brine) * (1.0 - 0.004 * (T_In - 30.0));
COP := 0.52 * (Condensing + 273.0) / MAX(Condensing - Evaporating, 15.0);
HeatKW := Full * Turning;
PowerKW := HeatKW / COP;
T_Leaving := T_In + HeatKW / (1.163 * MAX(Flow, 0.5));
END_FUNCTION_BLOCK
