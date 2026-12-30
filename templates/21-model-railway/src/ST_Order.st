(* What the service wants from the trains and the station. *)
TYPE ST_Order :
STRUCT
    PowerOn : BOOL;
    PowerOff : BOOL;
    StopAll : BOOL;
    Place : BOOL;                   (* each train stands on its own track of the station *)
    Forget : BOOL;                  (* nobody knows where the trains are *)
    Fault : BOOL;                   (* it stands until somebody has mended and reset it *)
    Run : BOOL;                     (* round and round; without it each goes home and stays *)
END_STRUCT
END_TYPE
