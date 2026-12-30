(* What the sensors and the meters of the boiler room measure. *)
TYPE ST_Water :
STRUCT
    T_Out : REAL := -6.0;           (* outdoor sensor [°C]; below -45 or above 45: broken *)
    T_Top : REAL := 42.0;           (* buffer tank [°C] *)
    T_Bottom : REAL := 38.0;
    T_HpIn : REAL := 38.0;          (* water to the heat pump *)
    T_HpOut : REAL := 42.0;         (* water from the heat pump *)
    T_Brine : REAL := 2.0;          (* from the boreholes *)
    T_HotTop : REAL := 53.0;        (* hot-water tank *)
    T_HotBottom : REAL := 50.0;
    Pressure : REAL := 1.7;         (* of the heating water [bar] *)
    HpHeatKW : REAL;                (* heat meter of the heat pump *)
    HpPowerKW : REAL;               (* electricity to the heat pump *)
    BoilerKW : REAL;                (* the electric boiler *)
    HeaterKW : REAL;                (* the electric heater of the hot-water tank *)
    HotWaterKW : REAL;              (* what the taps take *)
    GridKW : REAL;                  (* the main meter: heating, cars and everything else *)
    HpAlarm : BOOL;                 (* the heat pump's own alarm contact *)
    PumpAFault : BOOL;              (* motor protection *)
    PumpBFault : BOOL;
END_STRUCT
END_TYPE
