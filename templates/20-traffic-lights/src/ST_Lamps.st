(* One signal lamp each: to the outputs, and back from the lamps' current sensors. *)
TYPE ST_Lamps :
STRUCT
    MainRed : BOOL;
    MainYellow : BOOL;
    MainGreen : BOOL;
    LeftRed : BOOL;
    LeftYellow : BOOL;
    LeftGreen : BOOL;
    SideRed : BOOL;
    SideYellow : BOOL;
    SideGreen : BOOL;
    WalkSideRed : BOOL;             (* across the side road *)
    WalkSideGreen : BOOL;
    WalkMainRed : BOOL;             (* across the main road *)
    WalkMainGreen : BOOL;
    WaitSide : BOOL;                (* the light in the button: your wish is remembered *)
    WaitMain : BOOL;
END_STRUCT
END_TYPE
