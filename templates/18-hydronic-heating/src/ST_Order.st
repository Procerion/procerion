(* What the building needs now. *)
TYPE ST_Order :
STRUCT
    Heating : BOOL := TRUE;         (* the heating season *)
    Night : BOOL;                   (* a little colder in the rooms *)
    Room : REAL := 21.0;            (* [°C] *)
    TankSetpoint : REAL := 42.0;    (* no warmer than the circuits need [°C] *)
    HeatPump : BOOL;                (* the buffer tank wants heat *)
    HotWater : BOOL;                (* the hot-water tank wants heat *)
    MayStart : BOOL;                (* the compressor has rested *)
    MayStop : BOOL;                 (* the compressor has run long enough *)
    Legionella : BOOL;              (* heating the hot water against bacteria *)
    Exercise : BOOL;                (* in the summer: the pumps run a little every day *)
END_STRUCT
END_TYPE
