(* How it goes, since the last reset. Only the model knows how long each one waits. *)
TYPE ST_Figures :
STRUCT
    Cars : UDINT;
    People : UDINT;
    WaitMain : REAL;                (* mean for a car [s] *)
    WaitLeft : REAL;                (* [s] *)
    WaitSide : REAL;                (* [s] *)
    WaitCars : REAL;                (* all of them [s] *)
    WaitWalk : REAL;                (* mean for a person [s] *)
    WaitNow : REAL;                 (* the last hundred cars or so [s] *)
    CarsPerHour : REAL;             (* the last minutes *)
    Queue : INT;                    (* cars that stand still *)
    Cycle : REAL;                   (* the last round of the signals [s] *)
    AmbulanceWait : REAL;           (* the last one [s] *)
    BusWait : REAL;                 (* the last one [s] *)
END_STRUCT
END_TYPE
