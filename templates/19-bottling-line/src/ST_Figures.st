(* The figures of the shift, since the last reset. *)
TYPE ST_Figures :
STRUCT
    Total : UDINT;                  (* bottles over the checkweigher *)
    Good : UDINT;
    Rejected : UDINT;
    Cases : UDINT;
    Rate : REAL;                    (* bottles per minute now *)
    Availability : REAL;            (* time that runs, of the planned time [%] *)
    Performance : REAL;             (* speed, of the best rate [%] *)
    Quality : REAL;                 (* good bottles, of all [%] *)
    OEE : REAL;                     (* the three together [%] *)
    PlannedMin : REAL;              (* [min] *)
    RunMin : REAL;                  (* [min] *)
    Stops : UDINT;
    MinutesBetween : REAL;          (* running time for each stop [min] *)
    LongestStop : STRING[30];       (* the cause that has cost the most *)
END_STRUCT
END_TYPE
