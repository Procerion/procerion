(* Shared between the programs. The Control task writes the first group, Supervision the second. *)
VAR_GLOBAL
    Air : ST_Air;                   (* PlantModel, or your input modules *)
    Cmd : ST_Commands;              (* Regulation *)
    Unit : ST_Unit;                 (* Sequence *)
    Zones : ARRAY[1..4] OF ST_Zone; (* ZoneControl; the measurements from PlantModel *)
    PressureSetpoint : REAL := 120.0;   (* ZoneControl: supply duct [Pa] *)
    Hour : LREAL := 6.4;            (* PlantModel: time of day [h] *)
    Halt : BOOL;                    (* Regulation: one scan, back to the start of the sequence *)
    FrostTrip : BOOL;               (* Regulation: the coil is about to freeze *)

    Order : ST_Order;               (* Main *)
    Figures : ST_Figures;           (* Main *)
    Scene : ST_Scene;               (* Demo or the HMI *)
    ResetStop : BOOL;               (* Demo or the HMI: start again after a frost or fire stop *)
END_VAR
