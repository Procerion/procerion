(* The four zones and the duct pressure they need: 100 ms. *)
PROGRAM ZoneControl
VAR
    Vav : ARRAY[1..4] OF FB_VavZone;
    Pressure : FB_PressureReset;
    LeastFlow : ARRAY[1..4] OF REAL := [600.0, 600.0, 700.0, 350.0];    (* [m³/h] *)
    MostFlow : ARRAY[1..4] OF REAL := [3400.0, 3400.0, 4000.0, 1500.0];
    HeatSetpoint : REAL := 21.0;    (* [°C] *)
    CO2Limit : REAL := 950.0;       (* most air here [ppm] *)
    MostOpen : REAL;                (* [%] *)
    I : INT;
END_VAR
MostOpen := 0.0;
FOR I := 1 TO 4 DO
    Vav[I](Enable := Unit.SupplyOn, Occupied := Order.Occupied, AllAir := Order.NightCooling,
        CO2 := Zones[I].CO2, T_Room := Zones[I].T_Room, Flow := Zones[I].Flow,
        FlowMin := LeastFlow[I], FlowMax := MostFlow[I], CO2Low := CO2Limit - 350.0, CO2High := CO2Limit,
        HeatSetpoint := HeatSetpoint, CycleTime := T#100ms);
    Zones[I].Demand := Vav[I].Demand;
    Zones[I].FlowSetpoint := Vav[I].FlowSetpoint;
    Zones[I].Damper := Vav[I].Damper;
    Zones[I].Radiator := Vav[I].Radiator;
    MostOpen := MAX(MostOpen, Vav[I].Damper);
END_FOR;
Pressure(Enable := Unit.Running, MostOpen := MostOpen, CycleTime := T#100ms);
PressureSetpoint := Pressure.Setpoint;
END_PROGRAM
