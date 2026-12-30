(* Relative humidity [%] from temperature and water content, at sea level. *)
FUNCTION FC_RelativeHumidity : REAL
VAR_INPUT
    T : REAL;                       (* [°C] *)
    X : REAL;                       (* [g/kg dry air] *)
END_VAR
FC_RelativeHumidity := LIMIT(0.0, 100.0 * 101325.0 * X / (622.0 + X) / FC_SaturationPressure(T), 100.0);
END_FUNCTION
