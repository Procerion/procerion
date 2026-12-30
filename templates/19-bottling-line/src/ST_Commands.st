(* To the motors, valves and cylinders. *)
TYPE ST_Commands :
STRUCT
    BeltIn : BOOL;                  (* Drives *)
    BeltOut : BOOL;
    Horn : BOOL;
    Red : BOOL;                     (* the signal tower *)
    Yellow : BOOL;
    Green : BOOL;
    SpeedIn : REAL;                 (* Flows [m/s] *)
    SpeedOut : REAL;                (* Flows [m/s] *)
    Pump : REAL;                    (* Flows: juice to the buffer tank [%] *)
    EntryGate : BOOL;               (* Filler: open *)
    ExitGate : BOOL;                (* Filler: open *)
    NozzlesDown : BOOL;             (* Filler *)
    Valve1 : BOOL;                  (* Tracking: one for each nozzle *)
    Valve2 : BOOL;
    Valve3 : BOOL;
    Valve4 : BOOL;
    CapStop : BOOL;                 (* Capper: lets the bottle go *)
    CapClamp : BOOL;                (* Capper *)
    CapSpin : BOOL;                 (* Capper *)
    Reject : BOOL;                  (* Tracking: the pusher *)
    PackDown : BOOL;                (* Packer *)
    PackGrip : BOOL;                (* Packer *)
    PackOver : BOOL;                (* Packer: above the case *)
END_STRUCT
END_TYPE
