(* What the junction measures: PlantModel, or your input modules. *)
TYPE ST_Sensors :
STRUCT
    MainStop : BOOL;                (* loops at the stop line, 1 to 6 m before it *)
    MainFar : BOOL;                 (* loops 35 m before it *)
    LeftStop : BOOL;
    SideStop : BOOL;
    SideFar : BOOL;
    SideLoopFault : BOOL;           (* from the card that reads the loop: the wire is broken *)
    ButtonSide : BOOL;              (* someone wants to cross the side road *)
    ButtonMain : BOOL;              (* someone wants to cross the main road *)
    Bus : BOOL;                     (* on the main road, on its way to the stop line *)
    Ambulance : BOOL;               (* on the side road, on its way to the stop line *)
    Lit : ST_Lamps;                 (* the lamps that really shine *)
END_STRUCT
END_TYPE
