(* The line as the board shows it: 48 places of 11 cm. *)
TYPE ST_Picture :
STRUCT
    Empty : ARRAY[1..48] OF BOOL;
    Good : ARRAY[1..48] OF BOOL;
    Bad : ARRAY[1..48] OF BOOL;
END_STRUCT
END_TYPE
