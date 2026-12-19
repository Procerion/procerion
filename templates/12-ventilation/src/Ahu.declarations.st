VAR
    (* Operation *)
    RunRequest : BOOL := TRUE;     (* the unit runs while TRUE *)
    ResetFault : BOOL;             (* resets a fan fault or a frost stop *)
    SupplySetpoint : REAL := 19.0; (* °C *)
    StartDelay : TIME := T#20s;    (* damper open before the fans start *)
    FanFaultDelay : TIME := T#15s;
    FilterDelay : TIME := T#60s;
    TaskCycle : TIME := T#100ms;   (* the task's cycle, for the PI controller *)
    (* Measurements, °C, from the I/O or from the simulation *)
    OutdoorTemp : REAL;
    SupplyTemp : REAL;
    ExtractTemp : REAL;
    FrostTemp : REAL;
    SupplyFanRunning : BOOL;
    ExtractFanRunning : BOOL;
    FilterDirty : BOOL;
    (* State *)
    DamperOpen : BOOL;
    FansOn : BOOL;
    Fault : BOOL;
    FrostAlarm : BOOL;
    FanFault : BOOL;
    FilterAlarm : BOOL;
    Demand : REAL;                 (* 0..100 %: heat recovery first, then the heating coil *)
    HeatRecovery : REAL;           (* 0..100 % *)
    HeatValve : REAL;              (* 0..100 % *)
END_VAR
VAR
    (* Simulation: the model runs instead of the I/O while Simulation is TRUE *)
    Simulation : BOOL := TRUE;
    SimOutdoor : REAL := -5.0;
    SimWheelStops : BOOL;
    SimSupplyFanFails : BOOL;
    SimOutdoorTemp : REAL;
    SimSupplyTemp : REAL;
    SimExtractTemp : REAL;
    SimFrostTemp : REAL;
    SimSupplyFan : BOOL;
    SimExtractFan : BOOL;
    SimFilterDirty : BOOL;
END_VAR
VAR
    (* Inputs: 750-464 Pt1000 (0.1 °C per digit) and digital inputs *)
    AiOutdoor AT %IW0 : INT;
    AiSupply AT %IW1 : INT;
    AiExtract AT %IW2 : INT;
    AiFrost AT %IW3 : INT;
    DiSupplyFan AT %IX8.0 : BOOL;
    DiExtractFan AT %IX8.1 : BOOL;
    DiFilter AT %IX8.2 : BOOL;
    (* Outputs: 0-10 V (0..32767) and digital outputs; all off while Simulation is TRUE *)
    AoHeatValve AT %QW0 : INT;
    AoHeatRecovery AT %QW1 : INT;
    DoDamper AT %QX4.0 : BOOL;
    DoSupplyFan AT %QX4.1 : BOOL;
    DoExtractFan AT %QX4.2 : BOOL;
END_VAR
