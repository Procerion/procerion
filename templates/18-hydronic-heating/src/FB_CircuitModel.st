(* Model: a mixing valve, a pump, and radiators or a heated floor with thermostats in the rooms. *)
FUNCTION_BLOCK FB_CircuitModel
VAR_INPUT
    T_Supply : REAL;                (* the top of the tank [°C] *)
    Valve : REAL;                   (* [%] *)
    PumpOn : BOOL;
    Speed : REAL;                   (* [%] *)
    T_Room : REAL;                  (* [°C] *)
    Thermostat : REAL := 21.5;      (* closes above this [°C] *)
    DesignKW : REAL := 27.0;
    DesignFlow : REAL := 50.0;      (* on the coldest day [°C] *)
    DesignReturn : REAL := 40.0;
    Exponent : REAL := 1.3;
    CycleTime : TIME := T#100ms;
END_VAR
VAR_OUTPUT
    T_Flow : REAL := 35.0;
    T_Return : REAL := 30.0;
    Flow : REAL;                    (* [m³/h] *)
    FromTank : REAL;                (* the part of it that comes from the tank [m³/h] *)
    HeatKW : REAL;
END_VAR
VAR
    Dt : REAL;
    Position : REAL := 40.0;        (* of the valve motor [%] *)
    Turning : REAL;                 (* 0 to 1 *)
    Excess : REAL;
    MostFlow : REAL;
    Goal : REAL;
END_VAR
Dt := TIME_TO_REAL(CycleTime) / 1000.0;
(* The motor goes from closed to open in a minute. *)
Position := Position + LIMIT(-Dt / 0.6, LIMIT(0.0, Valve, 100.0) - Position, Dt / 0.6);
Turning := Turning + (SEL(PumpOn, 0.0, Speed / 100.0) - Turning) * MIN(Dt / 2.0, 1.0);
MostFlow := DesignKW / (1.163 * (DesignFlow - DesignReturn));
Flow := MostFlow * Turning * LIMIT(0.15, 1.0 - 0.6 * (T_Room - Thermostat), 1.0);
IF Flow > 0.02 THEN
    Goal := T_Return + Position / 100.0 * (T_Supply - T_Return);
    T_Flow := T_Flow + (Goal - T_Flow) * MIN(Dt / 5.0, 1.0);
    Excess := MAX((T_Flow + T_Return) / 2.0 - T_Room, 0.0) / ((DesignFlow + DesignReturn) / 2.0 - 21.0);
    HeatKW := DesignKW * EXPT(Excess, Exponent);
    HeatKW := MIN(HeatKW, 1.163 * Flow * MAX(T_Flow - T_Room, 0.0));
    Goal := T_Flow - HeatKW / (1.163 * Flow);
    T_Return := T_Return + (Goal - T_Return) * MIN(Dt / 20.0, 1.0);
ELSE
    HeatKW := 0.0;
    T_Flow := T_Flow + (T_Room - T_Flow) * MIN(Dt / 120.0, 1.0);
    T_Return := T_Return + (T_Room - T_Return) * MIN(Dt / 120.0, 1.0);
END_IF;
FromTank := Flow * Position / 100.0;
END_FUNCTION_BLOCK
