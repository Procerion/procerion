(* Shared between the programs. *)
VAR_GLOBAL
    Water : ST_Water;               (* PlantModel, or your input modules *)
    Radiators : ST_Circuit;         (* Demand and Circuits; the measurements from PlantModel *)
    FloorHeat : ST_Circuit;
    Cmd : ST_Commands;              (* Pumps, HeatSource and Demand *)
    Order : ST_Order;               (* Demand *)
    PowerLimit : REAL := 50.0;      (* the HMI: mean of a clock hour, main meter [kW] *)
    Forecast : REAL;                (* Demand: of the mean of this hour [kW] *)
    SensorFailed : BOOL;            (* Demand: the outdoor sensor *)
    PressureGone : BOOL;            (* Demand: the pumps would run dry *)
    FloorHot : BOOL;                (* Demand: bad for the floor *)
    Hour : LREAL := 5.5;            (* PlantModel: time of day [h] *)
    PlantSeconds : REAL := 0.1;     (* PlantModel: how much of the plant's time a scan is; 0.1 with a real plant *)
    NewStart : BOOL;                (* PlantModel: the time jumped, so the filters begin again *)

    Halt : BOOL;                    (* Pumps: one scan, back to the start of the sequence *)
    DryTrip : BOOL;                 (* Pumps: too little water, everything stops *)
    HpTrip : BOOL;                  (* Pumps: the heat pump has stopped with an alarm *)
    FloorTrip : BOOL;               (* Pumps: the floor heating was too hot *)
    StateText : STRING[40];         (* HeatSource *)

    Figures : ST_Figures;           (* Main *)
    Scene : ST_Scene;               (* Demo or the HMI *)
    ResetTrips : BOOL;              (* Demo or the HMI: start again after a stop *)
    Refill : BOOL;                  (* Demo or the HMI: opens the filling valve *)
    LegionellaNow : BOOL;           (* Demo or the HMI: do not wait for the week to pass *)
END_VAR
