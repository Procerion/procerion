(* Model: the air and the walls of a zone, with people, sun, radiators and ventilation. *)
FUNCTION_BLOCK FB_ZoneModel
VAR_INPUT
    Seconds : LREAL;                (* time gone since the last call, in the zone's own time *)
    Flow : REAL;                    (* [m³/h] *)
    T_Sup : REAL;
    X_Sup : REAL;                   (* [g/kg] *)
    T_Out : REAL;
    People : REAL;
    SunKW : REAL;
    RadiatorKW : REAL;
    Volume : REAL := 800.0;         (* [m³] *)
    Loss : REAL := 0.3;             (* through walls and windows [kW/K] *)
    Mass : REAL := 2.5;             (* [kWh/K] *)
END_VAR
VAR_OUTPUT
    CO2 : REAL := 450.0;            (* [ppm] *)
    T : REAL := 20.0;               (* [°C] *)
    X : REAL := 4.0;                (* [g/kg] *)
END_VAR
VAR
    Ppm : LREAL := 450.0;
    Temp : LREAL := 19.6;
    Water : LREAL := 4.0;
    Hours : LREAL;
    Changes : LREAL;                (* of the air, in this time *)
    HeatIn : REAL;                  (* [kW] *)
    V : REAL;
END_VAR
Hours := Seconds / 3600.0;
V := MAX(Flow, 0.05 * Volume);      (* some air always leaks in *)
Changes := MIN(V / Volume * Hours, 0.5);
Ppm := Ppm + (420.0 - Ppm) * Changes + People * 16000.0 / Volume * Hours;
Water := Water + (X_Sup - Water) * Changes + People * 45.0 / (1.2 * Volume) * Hours;
HeatIn := 0.075 * People + SunKW + RadiatorKW - Loss * (LREAL_TO_REAL(Temp) - T_Out)
    + 0.000335 * Flow * (T_Sup - LREAL_TO_REAL(Temp));
Temp := Temp + HeatIn / Mass * Hours;
CO2 := LREAL_TO_REAL(Ppm);
T := LREAL_TO_REAL(Temp);
X := LREAL_TO_REAL(Water);
END_FUNCTION_BLOCK
