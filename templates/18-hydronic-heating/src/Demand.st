(* What the building needs, and from where it is cheapest: 100 ms. *)
PROGRAM Demand
VAR
    RoomSetpoint : REAL := 21.0;    (* [°C] *)
    NightSetback : REAL := 1.0;     (* from 23:00 to 05:00 [K] *)
    HeatingStop : REAL := 14.0;     (* no heating when the mean of the day is warmer [°C] *)
    RadiatorFlow : REAL := 50.0;    (* at -20 °C outside [°C] *)
    FloorFlow : REAL := 35.0;       (* at -20 °C outside [°C] *)
    RoomShare : REAL := 1.5;        (* the water's correction for each degree in the room *)
    HotWaterFrom : REAL := 46.0;    (* top of the tank: the heat pump starts [°C] *)
    HotWaterTo : REAL := 53.0;      (* bottom of the tank: enough [°C] *)
    KillTemperature : REAL := 65.0; (* against legionella, in the whole tank [°C] *)
    Outdoor : FB_OutdoorSensor;
    Shortage : FB_DegreeMinutes;
    Guard : FB_PowerGuard;
    Care : FB_Compressor;           (* least time on and off, starts and hours *)
    HotMinutes : REAL;              (* the whole tank above KillTemperature *)
    SinceKill : LREAL := 60.0;      (* [h] *)
    KillEnded : UDINT;              (* times done *)
    H : REAL;
    T : REAL;
END_VAR
H := LREAL_TO_REAL(Hour);
Outdoor(Raw := Water.T_Out, Seconds := PlantSeconds, Restart := NewStart);
IF Outdoor.Mean > HeatingStop THEN
    Order.Heating := FALSE;
ELSIF Outdoor.Mean < HeatingStop - 2.0 THEN
    Order.Heating := TRUE;
END_IF;
Order.Night := H >= 23.0 OR H < 5.0;
Order.Room := RoomSetpoint - SEL(Order.Night, 0.0, NightSetback);

(* The heating curves, corrected a little by the rooms. *)
T := FC_HeatingCurve(Outdoor.T, Order.Room, -20.0, RadiatorFlow, RadiatorFlow - 10.0, 1.3);
Radiators.Setpoint := LIMIT(20.0, T + LIMIT(-4.0, RoomShare * (Order.Room - Radiators.T_Room), 4.0), 60.0);
T := FC_HeatingCurve(Outdoor.T, Order.Room, -20.0, FloorFlow, FloorFlow - 5.0, 1.1);
FloorHeat.Setpoint := LIMIT(20.0, T + LIMIT(-2.0, 0.5 * RoomShare * (Order.Room - FloorHeat.T_Room), 2.0), 40.0);

(* The tank is no warmer than the circuits need: every degree less saves electricity. *)
Order.TankSetpoint := MAX(Radiators.Setpoint, FloorHeat.Setpoint) + 3.0;
IF NOT Order.Heating OR Water.T_Bottom > Order.TankSetpoint OR Water.T_Top > Order.TankSetpoint + 5.0 THEN
    Order.HeatPump := FALSE;
ELSIF Water.T_Top < Order.TankSetpoint THEN
    Order.HeatPump := TRUE;
END_IF;

(* Hot water goes first. *)
IF Water.T_HotTop < HotWaterFrom OR Water.T_HotBottom < 32.0
    OR H >= 4.0 AND H < 5.0 AND Water.T_HotBottom < HotWaterTo - 3.0 THEN  (* full before the morning *)
    Order.HotWater := TRUE;
ELSIF Water.T_HotBottom >= HotWaterTo THEN
    Order.HotWater := FALSE;
END_IF;
(* Once a week, at night, the whole tank gets hot enough to kill legionella. *)
SinceKill := SinceKill + REAL_TO_LREAL(PlantSeconds) / 3600.0;
IF LegionellaNow OR SinceKill > 156.0 AND H >= 1.0 AND H < 4.0 THEN
    Order.Legionella := TRUE;
END_IF;
IF Order.Legionella AND Water.T_HotBottom >= KillTemperature THEN
    HotMinutes := HotMinutes + PlantSeconds / 60.0;
    IF HotMinutes >= 30.0 THEN
        Order.Legionella := FALSE;
        SinceKill := 0.0;
        KillEnded := KillEnded + 1;
    END_IF;
ELSE
    HotMinutes := 0.0;
END_IF;
Cmd.HotWaterHeater := NOT DryTrip AND (Order.Legionella AND Water.T_HotBottom < KillTemperature + 3.0 OR HpTrip AND Order.HotWater);

(* The boiler helps when the heat pump is not enough, within the power limit. *)
Shortage(Enable := Order.Heating, Setpoint := Order.TankSetpoint, T := Water.T_Top,
    Seconds := SEL(Cmd.ToHotWater AND Water.T_Top > Order.TankSetpoint - 8.0, PlantSeconds, 0.0),   (* a little hot water is no shortage *)
    StepSize := SEL(HpTrip, 120.0, 30.0));
Guard(PowerKW := Water.GridKW, HourOfDay := H, Seconds := PlantSeconds, LimitKW := PowerLimit, Restart := NewStart);
Cmd.BoilerSteps := MIN(Shortage.Steps, Guard.Steps);
IF DryTrip OR Water.T_Top > 70.0 THEN
    Cmd.BoilerSteps := 0;
END_IF;

Care(On := Cmd.Compressor, Seconds := PlantSeconds);
Order.MayStart := Care.MayStart;
Order.MayStop := Care.MayStop;
Forecast := Guard.Forecast;
SensorFailed := Outdoor.Failed;
PressureGone := Water.Pressure < 0.6;
FloorHot := FloorHeat.T_Flow > 42.0;
END_PROGRAM
