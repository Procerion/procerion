(* The weather, the faults and the clock of the model: from the demonstration or the HMI. *)
TYPE ST_Scene :
STRUCT
    OutdoorMean : REAL := -8.0;     (* mean of the day [°C] *)
    OutdoorSwing : REAL := 3.0;     (* up at 15:00 and down at 03:00 [°C] *)
    OutdoorHumidity : REAL := 85.0; (* at the mean temperature [%] *)
    Sun : REAL := 0.1;              (* 0 cloudy, 1 clear summer day *)
    FilterDirt : REAL := 1.0;       (* 1 clean, 2 twice the pressure drop *)
    WheelBroken : BOOL;             (* the belt is off *)
    NoHotWater : BOOL;              (* the heating plant has stopped *)
    Fire : BOOL;                    (* from the fire alarm *)
    TimeFactor : REAL := 60.0;      (* how fast the day and the rooms go; 1 is real time *)
    StartHour : REAL := 6.4;        (* where a new day starts [h] *)
    NewDay : UDINT;                 (* counts up: go to StartHour *)
END_STRUCT
END_TYPE
