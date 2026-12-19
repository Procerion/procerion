FUNCTION_BLOCK FB_AhuSim
(* A model of the air handling unit, so the program runs with Simulate and no hardware:
   outdoor air through the rotary heat exchanger and the heating coil to the supply fan,
   and the extract air back through the wheel. Times are counted with CycleTime, so the
   model runs faster when CycleTime is longer than the task's cycle. *)
VAR_INPUT
    Damper : BOOL;
    SupplyFan : BOOL;
    ExtractFan : BOOL;
    HeatRecovery : REAL;           (* 0..100 % *)
    HeatValve : REAL;              (* 0..100 % *)
    Outdoor : REAL := -5.0;        (* °C *)
    WheelStops : BOOL;             (* test: the wheel's belt breaks *)
    SupplyFanFails : BOOL;         (* test: the supply fan does not start *)
    CycleTime : TIME := T#100ms;
END_VAR
VAR_OUTPUT
    OutdoorTemp : REAL := -5.0;
    SupplyTemp : REAL := 15.0;
    ExtractTemp : REAL := 21.5;
    FrostTemp : REAL := 20.0;      (* the heating coil's return water *)
    SupplyFanRunning : BOOL;
    ExtractFanRunning : BOOL;
    FilterDirty : BOOL;
END_VAR
VAR
    Dt : REAL;
    SupplySpin : REAL;             (* seconds the fan has had its command *)
    ExtractSpin : REAL;
    Airflow : BOOL;
    AfterWheel : REAL;
    Target : REAL;
    FrostTarget : REAL;
    FilterHours : REAL;
    Room : REAL := 21.5;
END_VAR
Dt := TIME_TO_REAL(CycleTime) / 1000.0;
OutdoorTemp := Outdoor;
(* A fan runs 3 s after its command and stops at once. *)
IF SupplyFan AND NOT SupplyFanFails THEN
    SupplySpin := MIN(SupplySpin + Dt, 3.0);
ELSE
    SupplySpin := 0.0;
END_IF;
IF ExtractFan THEN
    ExtractSpin := MIN(ExtractSpin + Dt, 3.0);
ELSE
    ExtractSpin := 0.0;
END_IF;
SupplyFanRunning := SupplySpin >= 3.0;
ExtractFanRunning := ExtractSpin >= 3.0;
Airflow := Damper AND SupplyFanRunning;
(* The wheel gives back up to 80 % of the difference to the extract air. *)
IF ExtractFanRunning AND NOT WheelStops THEN
    AfterWheel := Outdoor + 0.8 * LIMIT(0.0, HeatRecovery, 100.0) / 100.0 * (ExtractTemp - Outdoor);
ELSE
    AfterWheel := Outdoor;
END_IF;
IF Airflow THEN
    (* The coil adds up to 25 K. *)
    Target := AfterWheel + 0.25 * LIMIT(0.0, HeatValve, 100.0);
    SupplyTemp := SupplyTemp + (Target - SupplyTemp) * Dt / 30.0;
    (* Cold air through the coil cools its return water. *)
    FrostTarget := 10.0 + 0.15 * LIMIT(0.0, HeatValve, 100.0) - 0.6 * MAX(0.0, 10.0 - AfterWheel);
    FilterHours := FilterHours + Dt / 3600.0;
ELSE
    (* Without air the unit slowly takes the temperature of the plant room. *)
    SupplyTemp := SupplyTemp + (Room - 6.0 - SupplyTemp) * Dt / 300.0;
    FrostTarget := 10.0 + 0.15 * LIMIT(0.0, HeatValve, 100.0);
END_IF;
FrostTemp := FrostTemp + (FrostTarget - FrostTemp) * Dt / 20.0;
(* The rooms follow the supply air slowly. *)
ExtractTemp := ExtractTemp + (Room + 0.2 * (SupplyTemp - 19.0) - ExtractTemp) * Dt / 600.0;
(* The filter is dirty after 500 hours of running. *)
FilterDirty := FilterHours > 500.0;
END_FUNCTION_BLOCK
