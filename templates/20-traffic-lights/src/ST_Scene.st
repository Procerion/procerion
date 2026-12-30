(* The traffic and the faults of the model: from the demonstration or the HMI. *)
TYPE ST_Scene :
STRUCT
    MainFlow : REAL := 450.0;       (* cars per hour, each way *)
    LeftFlow : REAL := 70.0;        (* each way *)
    SideFlow : REAL := 160.0;       (* each way *)
    WalkFlow : REAL := 60.0;        (* people per hour, across each road *)
    FollowDay : BOOL;               (* the traffic is the share of these that the time of day gives *)
    Bus : BOOL;                     (* turns TRUE: one comes *)
    Ambulance : BOOL;               (* turns TRUE: one comes *)
    LoopBroken : BOOL;              (* on the side road *)
    RedBroken : BOOL;               (* the red lamps of the main road *)
    RelayStuck : BOOL;              (* green for people across the main road, all the time *)
    StartHour : REAL := 7.5;        (* time of day when NewDay counts up [h] *)
    NewDay : UDINT;
END_STRUCT
END_TYPE
