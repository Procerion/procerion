(* What the line's sequence wants from the machines. *)
TYPE ST_Order :
STRUCT
    Belts : BOOL;
    TakeIn : BOOL;                  (* the filler takes in new bottles *)
    Work : BOOL;                    (* capper and packer *)
    Running : BOOL;
    Changing : BOOL;                (* to another bottle: the line is cleared *)
    Horn : BOOL;                    (* a warning before anything moves *)
    Planned : BOOL;                 (* the operator stopped, or the order is ready *)
END_STRUCT
END_TYPE
