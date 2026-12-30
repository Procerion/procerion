(* What happens on the simulated railway: from the demonstration or the HMI. *)
TYPE ST_Scene :
STRUCT
    HandSpeed : REAL;               (* where somebody has set the handset for the goods train [%] *)
    Carriage : BOOL;                (* one has come loose, and stands in the west curve *)
    ShortCircuit : BOOL;
    StopButton : BOOL;              (* on the command station *)
    PointsStuck : BOOL;             (* the east points *)
    BarrierStuck : BOOL;
    CableOut : BOOL;                (* no network to the station: the trains drive on *)
    PutHome : BOOL;                 (* a hand puts the trains on their tracks *)
END_STRUCT
END_TYPE
