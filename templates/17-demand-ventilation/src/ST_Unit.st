(* Where the air handling unit is in its sequence. *)
TYPE ST_Unit :
STRUCT
    DampersOpen : BOOL;             (* outdoor and exhaust dampers *)
    SupplyOn : BOOL;
    ExtractOn : BOOL;
    Preheat : BOOL;                 (* warm water in the coil before the air comes *)
    Running : BOOL;
    FireMode : BOOL;                (* extracts smoke, supplies nothing *)
    FrostStop : BOOL;
    StateText : STRING[40];
END_STRUCT
END_TYPE
