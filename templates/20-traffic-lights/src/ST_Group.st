(* A signal group: the lights that always change together. *)
TYPE ST_Group :
STRUCT
    Red : BOOL := TRUE;
    Yellow : BOOL;
    Green : BOOL;
    State : INT;                    (* 0 red, 1 red and yellow, 2 green, 3 ends: yellow, or green that flashes *)
    Steady : BOOL;                  (* green that does not flash: people may begin to cross *)
    GreenFor : REAL;                (* [s] *)
    RedFor : REAL;                  (* [s] *)
END_STRUCT
END_TYPE
