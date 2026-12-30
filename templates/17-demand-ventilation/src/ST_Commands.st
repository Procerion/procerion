(* What the program gives to the air handling unit. *)
TYPE ST_Commands :
STRUCT
    SupplySpeed : REAL;             (* supply fan [%] *)
    ExtractSpeed : REAL;            (* extract fan [%] *)
    Wheel : REAL;                   (* heat recovery wheel [%] *)
    HeatingValve : REAL;            (* [%] *)
    CoolingValve : REAL;            (* [%] *)
END_STRUCT
END_TYPE
