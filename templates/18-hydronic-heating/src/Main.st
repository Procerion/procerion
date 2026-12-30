(* Supervision, every second: energy, key figures, and the pumps' exercise in the summer. *)
PROGRAM Main
VAR
    ResetEnergy : BOOL;             (* from the HMI *)
    ClockText : STRING[8];
    Hours : LREAL;
    Idle : LREAL;                   (* since the pumps last ran [h] *)
END_VAR
VAR_TEMP
    Heat : LREAL;
END_VAR
(* The energy of the plant's own day, which may go faster than the clock on the wall. *)
Hours := REAL_TO_LREAL(Scene.TimeFactor) / 3600.0;
IF ResetEnergy THEN
    Figures.HpKWh := 0.0;
    Figures.BoilerKWh := 0.0;
    Figures.PowerKWh := 0.0;
    Figures.HotWaterKWh := 0.0;
    Figures.DayCOP := 0.0;
END_IF;
Figures.LoadKW := Radiators.HeatKW + FloorHeat.HeatKW;
Figures.HpKWh := Figures.HpKWh + Water.HpHeatKW * Hours;
Figures.BoilerKWh := Figures.BoilerKWh + (Water.BoilerKW + Water.HeaterKW) * Hours;
Figures.PowerKWh := Figures.PowerKWh + (Water.HpPowerKW + Water.BoilerKW + Water.HeaterKW) * Hours;
Figures.HotWaterKWh := Figures.HotWaterKWh + Water.HotWaterKW * Hours;
IF Water.HpHeatKW > 5.0 THEN
    Figures.COP := Water.HpHeatKW / Water.HpPowerKW;
ELSE
    Figures.COP := 0.0;
END_IF;
Heat := Figures.HpKWh + Figures.BoilerKWh;
IF Heat > 1.0 THEN
    Figures.Coverage := LREAL_TO_REAL(100.0 * Figures.HpKWh / Heat);
    Figures.DayCOP := LREAL_TO_REAL(Heat / Figures.PowerKWh);
END_IF;

(* A pump that stands still all summer may never start again: a quarter of an hour every day. *)
IF Order.Heating THEN
    Idle := 0.0;
    Order.Exercise := FALSE;
ELSE
    Idle := Idle + Hours;
    IF Idle >= 24.25 THEN
        Idle := 0.25;
    END_IF;
    Order.Exercise := Idle < 0.25;
END_IF;
ClockText := FC_HourText(LREAL_TO_REAL(Hour));
END_PROGRAM
