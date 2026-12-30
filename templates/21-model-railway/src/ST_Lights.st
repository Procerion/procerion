(* The PLC's own outputs: to relays or lamps. *)
TYPE ST_Lights :
STRUCT
    AGreen : BOOL;                  (* the signals at the end of the two tracks *)
    ARed : BOOL;
    BGreen : BOOL;
    BRed : BOOL;
    Barrier : BOOL;                 (* TRUE: down *)
    RoadLeft : BOOL;                (* the two red lamps that flash at the road *)
    RoadRight : BOOL;
    Bell : BOOL;
    Whistle : BOOL;                 (* the guard's, when a train may leave *)
    Platform : BOOL;
    Houses : BOOL;
    Fault : BOOL;
END_STRUCT
END_TYPE
