(* The bottles of the model, the one in front first. *)
TYPE ST_Bottles :
STRUCT
    Count : INT;
    Place : ARRAY[1..60] OF REAL;   (* along the line [m] *)
    Juice : ARRAY[1..60] OF REAL;   (* [g] *)
    Tare : ARRAY[1..60] OF REAL;    (* [g] *)
    Cap : ARRAY[1..60] OF INT;      (* 0 none, 1 on, 2 crooked *)
END_STRUCT
END_TYPE
