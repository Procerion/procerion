(* Shared between the programs. *)
VAR_GLOBAL
    Sens : ST_Sensors;              (* PlantModel, or your input modules *)
    Out : ST_Lamps;                 (* Lamps: to your output modules *)
    Order : ST_Order;               (* Mode and Stage *)
    MainRoad : ST_Group;            (* Groups *)
    LeftTurn : ST_Group;
    SideRoad : ST_Group;
    WalkSide : ST_Group;            (* across the side road, with the main road *)
    WalkMain : ST_Group;            (* across the main road, with the side road *)

    AskSide : BOOL;                 (* Lamps: the button is remembered until green *)
    AskMain : BOOL;
    LeftWaits : BOOL;               (* Demand *)
    SideWaits : BOOL;               (* Demand *)
    MainMayEnd : BOOL;              (* Demand *)
    LeftMayEnd : BOOL;              (* Demand *)
    SideMayEnd : BOOL;              (* Demand *)
    AllAreRed : BOOL;               (* Groups *)
    Blink : BOOL;                   (* Groups: half a second on and off *)

    GreenConflict : BOOL;           (* Monitor: two that cross each other shine green *)
    RedMissing : BOOL;              (* Monitor: a red lamp should shine, and does not *)
    ConflictTrip : BOOL;            (* Lamps: these two make the signals flash until they are reset *)
    RedTrip : BOOL;
    Trip : BOOL;
    ResetTrips : BOOL;              (* the HMI or Demo *)

    FixedPlan : BOOL;               (* the HMI: fixed times, as before there were loops *)
    NightWanted : BOOL;             (* Main: flash now *)
    ForceNight : BOOL;              (* the HMI or Demo *)
    ModeText : STRING[40];          (* Mode *)
    StageText : STRING[40];         (* Stage *)
    Hour : LREAL := 7.5;            (* PlantModel: time of day [h] *)
    CountMain : UDINT;              (* PlantModel: cars so far *)
    CountLeft : UDINT;
    CountSide : UDINT;
    CountWalk : UDINT;              (* PlantModel: people so far *)
    LossMain : LREAL;               (* PlantModel: their waiting in all [s] *)
    LossLeft : LREAL;
    LossSide : LREAL;
    LossWalk : LREAL;
    Figures : ST_Figures;           (* Main *)
    Scene : ST_Scene;               (* Demo or the HMI *)
END_VAR
