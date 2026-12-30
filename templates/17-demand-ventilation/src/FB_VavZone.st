(* Air to a zone after need: CO2 and temperature ask for a flow between least and most, and the
   damper holds that flow whatever the duct pressure is. The radiator holds the zone warm. *)
FUNCTION_BLOCK FB_VavZone
VAR_INPUT
    Enable : BOOL;                  (* the unit runs *)
    Occupied : BOOL;                (* working hours *)
    AllAir : BOOL;                  (* night cooling or smoke: most air *)
    CO2 : REAL;                     (* [ppm] *)
    T_Room : REAL;                  (* [°C] *)
    Flow : REAL;                    (* measured [m³/h] *)
    FlowMin : REAL := 300.0;        (* [m³/h] *)
    FlowMax : REAL := 1000.0;       (* [m³/h] *)
    CO2Low : REAL := 600.0;         (* more air from here [ppm] *)
    CO2High : REAL := 950.0;        (* most air here *)
    CoolFrom : REAL := 22.5;        (* more air from here [°C] *)
    CoolFull : REAL := 24.5;        (* most air here *)
    HeatSetpoint : REAL := 21.0;    (* radiator, working hours [°C] *)
    Setback : REAL := 2.0;          (* lower outside working hours [K] *)
    CycleTime : TIME := T#100ms;
END_VAR
VAR_OUTPUT
    Demand : REAL;                  (* [%] *)
    FlowSetpoint : REAL;            (* [m³/h] *)
    Damper : REAL;                  (* [%] *)
    Radiator : REAL;                (* [%] *)
END_VAR
VAR
    FlowLoop : FB_PI;
    ForAir : REAL;
    ForCooling : REAL;
    Goal : REAL;
END_VAR
ForAir := LIMIT(0.0, (CO2 - CO2Low) / MAX(CO2High - CO2Low, 1.0), 1.0);
ForCooling := LIMIT(0.0, (T_Room - CoolFrom) / MAX(CoolFull - CoolFrom, 0.1), 1.0);
IF AllAir THEN
    Demand := 100.0;
ELSE
    Demand := 100.0 * MAX(ForAir, ForCooling);
END_IF;
IF Enable THEN
    FlowSetpoint := FlowMin + Demand / 100.0 * (FlowMax - FlowMin);
ELSE
    FlowSetpoint := 0.0;
END_IF;
(* In % of the largest flow, so the same tuning suits every size. *)
FlowLoop(Enable := Enable, SP := 100.0 * FlowSetpoint / FlowMax, PV := 100.0 * Flow / FlowMax,
    Kp := 0.4, Ti := T#5s, LowLimit := 5.0, HighLimit := 100.0, CycleTime := CycleTime);
Damper := FlowLoop.Y;

Goal := HeatSetpoint;
IF NOT Occupied THEN
    Goal := Goal - Setback;
END_IF;
Radiator := LIMIT(0.0, 60.0 * (Goal + 0.5 - T_Room), 100.0);
END_FUNCTION_BLOCK
