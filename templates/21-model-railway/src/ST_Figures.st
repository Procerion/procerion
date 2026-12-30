TYPE ST_Figures :
STRUCT
    Rounds : UDINT;                 (* both trains, since the start *)
    RoundsPerHour : REAL;           (* the last five minutes or so *)
    ServiceFor : REAL;              (* this service has lasted [min] *)
    StopsForFault : UDINT;
    MostCurrent : REAL;             (* [A] *)
END_STRUCT
END_TYPE
