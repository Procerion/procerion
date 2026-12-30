(* The faults of the model: from the demonstration or the HMI. *)
TYPE ST_Scene :
STRUCT
    NoBottles : BOOL;               (* the infeed is empty *)
    NoCaps : BOOL;                  (* the cap hopper is empty *)
    NoCases : BOOL;
    NoJuice : BOOL;                 (* nothing comes to the buffer tank *)
    CrookedCap : BOOL;              (* turns TRUE: the next cap goes on crooked *)
    PusherStuck : BOOL;
    GuardOpen : BOOL;
    EStop : BOOL;
    Clog : REAL;                    (* nozzle 3, gives this much less juice [%] *)
END_STRUCT
END_TYPE
