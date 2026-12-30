(* Water in the air [g/kg dry air] from temperature and relative humidity, at sea level. *)
FUNCTION FC_WaterContent : REAL
VAR_INPUT
    T : REAL;                       (* [°C] *)
    RH : REAL;                      (* [%] *)
END_VAR
VAR
    Vapour : REAL;
END_VAR
Vapour := LIMIT(0.0, RH, 100.0) / 100.0 * FC_SaturationPressure(T);
FC_WaterContent := 622.0 * Vapour / (101325.0 - Vapour);
END_FUNCTION
