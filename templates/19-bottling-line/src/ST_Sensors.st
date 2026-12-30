(* What the line measures: PlantModel, or your input modules. *)
TYPE ST_Sensors :
STRUCT
    EStopOk : BOOL := TRUE;         (* from the safety relay *)
    GuardsClosed : BOOL := TRUE;
    Air : REAL := 6.2;              (* compressed air [bar] *)
    Level : REAL := 60.0;           (* juice in the buffer tank [%] *)
    EntryEye : BOOL;                (* a bottle passes the gate into the filler *)
    ExitEye : BOOL;                 (* a bottle passes the gate out *)
    FillerFull : BOOL;              (* the fourth bottle stands under its nozzle *)
    NozzlesAreDown : BOOL;
    NozzlesAreUp : BOOL := TRUE;
    CapEye : BOOL;                  (* a bottle stands at the capper *)
    CapGoneEye : BOOL;              (* and has left it *)
    Torque : REAL;                  (* of the capper [Nm] *)
    Angle : REAL;                   (* since the clamp closed [turns] *)
    ScaleEye : BOOL;                (* a bottle is on the checkweigher *)
    Weight : REAL;                  (* bottle and juice, unfiltered [g] *)
    RejectEye : BOOL;               (* a bottle falls into the reject bin *)
    QueueEye : BOOL;                (* bottles stand in line before the packer *)
    PackEye : BOOL;                 (* six bottles stand at the packer *)
    ArmDown : BOOL;
    ArmUp : BOOL := TRUE;
    CaseReady : BOOL := TRUE;       (* an empty case *)
    Encoder : LREAL;                (* how far the outfeed belt has run [m] *)
END_STRUCT
END_TYPE
