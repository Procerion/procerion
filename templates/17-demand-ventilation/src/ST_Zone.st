(* A zone with its VAV dampers, room sensors and radiators. *)
TYPE ST_Zone :
STRUCT
    CO2 : REAL := 450.0;            (* [ppm] *)
    T_Room : REAL := 20.0;          (* [°C] *)
    Flow : REAL;                    (* supply air [m³/h] *)
    FlowSetpoint : REAL;            (* [m³/h] *)
    Damper : REAL := 20.0;          (* [%] *)
    Radiator : REAL;                (* [%] *)
    Demand : REAL;                  (* 0 least air, 100 most [%] *)
    People : REAL;                  (* only known to the model *)
END_STRUCT
END_TYPE
