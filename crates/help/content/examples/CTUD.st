(* @fields 40 *)
PROGRAM Main
VAR
(* @declare *)
    CarIn : BOOL;
    CarOut : BOOL;
    Clear : BOOL;
    ParkingFull : BOOL;
    Cars : CTUD;
(* @end *)
END_VAR
(* @insert *)
Cars(CU := CarIn, CD := CarOut, R := Clear, LD := FALSE, PV := 40);
ParkingFull := Cars.QU;
(* @end *)
END_PROGRAM
