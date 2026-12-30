(* The command station and its network, for the HMI and the other programs. *)
TYPE ST_Rail :
STRUCT
    Online : BOOL;                  (* the station answers *)
    Power : BOOL;                   (* in the rails *)
    Stopped : BOOL;                 (* somebody pressed stop on a handset or the station *)
    Short : BOOL;
    Good : BOOL;                    (* the trains may drive *)
    Current : REAL;                 (* [A] *)
    Voltage : REAL;                 (* [V] *)
    Temperature : INT;              (* in the station [degrees C] *)
END_STRUCT
END_TYPE
