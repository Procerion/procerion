(* A heating circuit with a mixing valve and a pump. *)
TYPE ST_Circuit :
STRUCT
    T_Flow : REAL := 35.0;          (* to the rooms [°C] *)
    T_Return : REAL := 30.0;        (* from the rooms [°C] *)
    T_Room : REAL := 21.0;          (* [°C] *)
    Setpoint : REAL := 35.0;        (* of T_Flow, from the heating curve [°C] *)
    Valve : REAL := 40.0;           (* 0 only return water, 100 only from the tank [%] *)
    Speed : REAL := 50.0;           (* the pump [%] *)
    Flow : REAL;                    (* [m³/h] *)
    HeatKW : REAL;                  (* heat meter *)
END_STRUCT
END_TYPE
