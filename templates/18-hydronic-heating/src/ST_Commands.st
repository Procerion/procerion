(* What the program gives to the boiler room. *)
TYPE ST_Commands :
STRUCT
    SourcePumps : BOOL;             (* brine pump and charging pump *)
    Compressor : BOOL;
    ToHotWater : BOOL;              (* three-way valve: the hot-water tank, not the buffer tank *)
    BoilerSteps : INT;              (* steps of the electric boiler *)
    HotWaterHeater : BOOL;
    RadiatorPumpA : BOOL;
    RadiatorPumpB : BOOL;
    FloorPump : BOOL;
END_STRUCT
END_TYPE
