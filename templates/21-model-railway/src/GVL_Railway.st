(* Shared between the programs.

   The blocks: 1 track A of the station, 2 track B, 3 the east points, 4 the east curve, 5 the straight with the
   level crossing, 6 the west curve, 7 the west points. The trains go 1 (or 2), 3, 4, 5, 6, 7 and home. *)
VAR_GLOBAL
    Simulated : BOOL := TRUE;       (* FALSE: the real command station at StationAddress *)
    StationAddress : STRING[60] := 'udp://192.168.0.111:21105';
    Station : FB_Z21;               (* Connection *)
    Blocks : FB_BLOCKS;             (* Dispatch *)
    AnswerData : ARRAY[0..255] OF BYTE;     (* Layout: what the simulated station answers *)
    AnswerCount : INT;

    Rail : ST_Rail;                 (* Connection *)
    Track : ST_Track;               (* Dispatch *)
    Order : ST_Order;               (* Service *)
    Passenger : ST_Train;           (* number 1, at home on track A *)
    Goods : ST_Train := (Address := 4, Cruise := 40.0);     (* number 2, track B *)
    Lights : ST_Lights;             (* Lamps: to your output modules *)

    WestFor : INT;                  (* Dispatch: the train that has the west points, or 0 *)
    EastFor : INT;
    GateWanted : BOOL;              (* Dispatch: a train has the block with the crossing, or the one before *)
    WestReady : BOOL;               (* Ways: they lie right, and do not move *)
    EastReady : BOOL;
    GateReady : BOOL;               (* Ways: the barriers are down *)
    WestFailed : BOOL;
    EastFailed : BOOL;
    GateFailed : BOOL;
    GateWarns : BOOL;
    GateLeft : BOOL;
    GateRight : BOOL;
    GateDown : BOOL;

    ServiceWanted : BOOL;           (* the HMI or Demo: the railway is open *)
    ResetFault : BOOL;              (* the HMI or Demo *)
    StopNow : BOOL;                 (* the HMI: every train stands at once *)
    Evening : BOOL;                 (* the HMI or Demo *)
    PlatformStop : TIME := T#12s;   (* the HMI: how long the passenger train stands *)
    ServiceText : STRING[60];       (* Service *)
    Figures : ST_Figures;           (* Main *)
    Scene : ST_Scene;               (* Demo or the HMI *)
END_VAR
