(* Pressure of water vapour in saturated air [Pa], over ice below 0 °C (Magnus). *)
FUNCTION FC_SaturationPressure : REAL
VAR_INPUT
    T : REAL;                       (* [°C] *)
END_VAR
IF T >= 0.0 THEN
    FC_SaturationPressure := 611.2 * EXP(17.62 * T / (243.12 + T));
ELSE
    FC_SaturationPressure := 611.2 * EXP(22.46 * T / (272.62 + T));
END_IF;
END_FUNCTION
