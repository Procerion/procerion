(* What the supervision wants from the unit and the zones. *)
TYPE ST_Order :
STRUCT
    Start : BOOL;                   (* the unit is to run *)
    Occupied : BOOL;                (* working hours: ordinary room temperature *)
    NightCooling : BOOL;            (* all zones take cool night air *)
    SupplyTemperature : REAL := 19.0;   (* [°C] *)
END_STRUCT
END_TYPE
