(* One train, for the HMI. *)
TYPE ST_Train :
STRUCT
    Address : INT := 3;             (* of the decoder *)
    Cruise : REAL := 50.0;          (* [%] *)
    ByHand : BOOL;                  (* a handset drives it; it still stops where it must *)
    Order : REAL;                   (* what the block section lets it do [%] *)
    Speed : REAL;                   (* what the station sends to it [%] *)
    ScaleSpeed : REAL;              (* as on a real railway [km/h] *)
    Block : INT;
    NextBlock : INT;
    Placed : BOOL;
    Waiting : BOOL;                 (* for the next block *)
    InStation : BOOL;
    Home : BOOL;
    Late : BOOL;                    (* did not come to the next block *)
    Obstacle : BOOL;                (* something it left behind stands in the next block *)
    Go : BOOL;                      (* the signal at the end of its track is green *)
    Rounds : UDINT;
    Waited : REAL;                  (* for others, in all [s] *)
    StateText : STRING[40];
END_STRUCT
END_TYPE
