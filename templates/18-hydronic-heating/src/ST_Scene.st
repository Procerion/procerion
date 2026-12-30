(* The weather, the faults and the clock of the model: from the demonstration or the HMI. *)
TYPE ST_Scene :
STRUCT
    OutdoorMean : REAL := -6.0;     (* mean of the day [°C] *)
    OutdoorSwing : REAL := 3.0;     (* up at 15:00 and down at 03:00 [°C] *)
    CarsKW : REAL := 4.0;           (* the cars that charge *)
    HeatPumpFault : BOOL;
    PumpAFault : BOOL;
    SensorBroken : BOOL;            (* the wire of the outdoor sensor *)
    FloorValveStuck : BOOL;         (* fully open *)
    Leak : REAL;                    (* [bar per hour] *)
    TimeFactor : REAL := 60.0;      (* how fast the day, the tanks and the rooms go; 1 is real time *)
    StartHour : REAL := 5.5;        (* where a new day starts [h] *)
    NewDay : UDINT;                 (* counts up: go to StartHour *)
END_STRUCT
END_TYPE
