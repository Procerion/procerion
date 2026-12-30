(* Model: a fan, its filter and the unit's resistance, blowing into ducts with VAV dampers. *)
FUNCTION_BLOCK FB_FanModel
VAR_INPUT
    Speed : REAL;                   (* [%] *)
    Opening : REAL;                 (* all dampers together: m³/s at 1 Pa *)
    Dirt : REAL := 1.0;             (* 1: a clean filter *)
    FanPressure : REAL := 850.0;    (* at full speed without flow [Pa] *)
    CycleTime : TIME := T#100ms;
END_VAR
VAR_OUTPUT
    Flow : REAL;                    (* [m³/h] *)
    DuctPressure : REAL;            (* [Pa] *)
    FilterDrop : REAL;              (* [Pa] *)
    PowerKW : REAL;
END_VAR
VAR
    Running : REAL;                 (* the fan's own speed, 0 to 1 *)
    Q : REAL;                       (* [m³/s] *)
    Total : REAL;                   (* what the fan gives [Pa] *)
    Goal : REAL;
    Dt : REAL;
END_VAR
VAR CONSTANT
    CURVE : REAL := 16.0;           (* the fan's pressure falls with the flow [Pa/(m³/s)²] *)
    COILS : REAL := 26.0;           (* dampers, wheel and coils *)
    FILTER : REAL := 9.0;           (* a clean filter: 80 Pa at 3 m³/s *)
END_VAR
Dt := TIME_TO_REAL(CycleTime) / 1000.0;
Running := Running + LIMIT(-Dt / 15.0, LIMIT(0.0, Speed, 100.0) / 100.0 - Running, Dt / 15.0);
Total := FanPressure * Running * Running;
Goal := Total / (1.0 + (CURVE + COILS + FILTER * Dirt) * Opening * Opening);
DuctPressure := DuctPressure + (Goal - DuctPressure) * MIN(Dt / 0.8, 1.0);
Q := Opening * SQRT(MAX(DuctPressure, 0.0));
Flow := 3600.0 * Q;
FilterDrop := FILTER * Dirt * Q * Q;
PowerKW := MAX(Total - CURVE * Q * Q, 0.0) * Q / 600.0 + 0.12 * Running * Running * Running;
END_FUNCTION_BLOCK
