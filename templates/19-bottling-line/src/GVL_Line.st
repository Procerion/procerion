(* Shared between the programs. *)
VAR_GLOBAL
    Sens : ST_Sensors;              (* PlantModel, or your input modules *)
    Cmd : ST_Commands;              (* the sequences, Drives, Flows and Tracking *)
    Order : ST_Order;               (* Line *)
    StartCmd : BOOL;                (* the HMI or Demo *)
    StopCmd : BOOL;                 (* the HMI or Demo: runs the line empty, and stops *)
    ResetTrips : BOOL;              (* the HMI or Demo: after a fault *)
    WantedFormat : INT := 2;        (* the HMI or Demo: 1 to 4 *)
    ActiveFormat : INT := 2;        (* Main: changes when the line is cleared *)
    Bottle : ST_Format;             (* Main: the one on the line *)
    F033 : ST_Format := (Name := '0.33 l', Target := 330.0, Tolerance := 10.0, Tare := 22.0, Diameter := 0.062, CapTorque := 1.2, Speed := 0.55, BestRate := 80.0);
    F050 : ST_Format := (Name := '0.5 l', Target := 500.0, Tolerance := 15.0, Tare := 26.0, Diameter := 0.068, CapTorque := 1.5, Speed := 0.5, BestRate := 62.0);
    F100 : ST_Format := (Name := '1 l', Target := 1000.0, Tolerance := 20.0, Tare := 38.0, Diameter := 0.085, CapTorque := 1.8, Speed := 0.45, BestRate := 36.0);
    OwnFormat : ST_Format := (Name := 'Own bottle', Target := 750.0, Tolerance := 18.0, Tare := 32.0, Diameter := 0.078, CapTorque := 1.6, Speed := 0.45, BestRate := 44.0);   (* the recipes *)

    EStopTrip : BOOL;               (* Drives: these stop the line until they are reset *)
    GuardTrip : BOOL;
    AirTrip : BOOL;
    CapTrip : BOOL;
    RejectTrip : BOOL;
    AirLow : BOOL;                  (* Flows *)
    NewRound : BOOL;                (* Demo: the figures begin again *)
    Trip : BOOL;                    (* Drives: any of them *)
    Halt : BOOL;                    (* Drives: the machines go back to the start of their sequence *)

    Inside : INT;                   (* Tracking: bottles in the filler *)
    FillDone : BOOL;                (* Tracking: every valve has closed *)
    Filling : BOOL;                 (* Filler *)
    Purging : BOOL;                 (* Filler: lets out bottles that were not filled to the end *)
    Starved : BOOL;                 (* Filler: waits for bottles *)
    Blocked : BOOL;                 (* Filler: the bottles cannot leave *)
    CapCount : UDINT;               (* Capper: one more is done *)
    CapGood : BOOL;                 (* Capper: how it went *)
    CapsFail : BOOL;                (* Tracking: three wrong in a row *)
    RejectMissed : BOOL;            (* Tracking: a bad bottle did not fall into the bin *)
    TotalBottles : UDINT;           (* Tracking: over the checkweigher *)
    GoodBottles : UDINT;            (* Tracking *)
    Flow1 : REAL;                   (* Tracking: what each nozzle gives [g/s] *)
    Flow2 : REAL;
    Flow3 : REAL;
    Flow4 : REAL;
    LineEmpty : BOOL;               (* Tracking *)
    OrderReady : BOOL;              (* Main *)
    StateText : STRING[40];         (* Line *)
    Cases : UDINT;                  (* Packer *)

    Figures : ST_Figures;           (* Main *)
    Scene : ST_Scene;               (* Demo or the HMI *)
    Bottles : ST_Bottles;           (* PlantModel *)
    Picture : ST_Picture;           (* PlantModel *)
END_VAR
