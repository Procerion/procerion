(* What a kind of bottle needs. *)
TYPE ST_Format :
STRUCT
    Name : STRING[20];
    Target : REAL;                  (* juice in the bottle [g] *)
    Tolerance : REAL;               (* more wrong than this is rejected [g] *)
    Tare : REAL;                    (* the bottle and its cap [g] *)
    Diameter : REAL;                (* [m] *)
    CapTorque : REAL;               (* [Nm] *)
    Speed : REAL;                   (* of the belts [m/s] *)
    BestRate : REAL;                (* bottles per minute, when nothing is in the way *)
END_STRUCT
END_TYPE
