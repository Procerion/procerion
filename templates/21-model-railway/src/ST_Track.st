(* What the feedback modules see. Occupied has one for each block; the rest are short pieces near the end of
   a block, where a train that must wait stops, and contacts. *)
TYPE ST_Track :
STRUCT
    Occupied : ARRAY[1..32] OF BOOL;
    AtEnd : ARRAY[1..32] OF BOOL;
    WestToA : BOOL;                 (* the blades of the west points lie towards track A *)
    EastToA : BOOL;
    BarrierDown : BOOL;
END_STRUCT
END_TYPE
