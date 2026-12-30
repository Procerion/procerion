(* Key figures and energy, worked out by the supervision. *)
TYPE ST_Figures :
STRUCT
    COP : REAL;                     (* of the heat pump, now *)
    DayCOP : REAL;                  (* since the reset *)
    Coverage : REAL;                (* the heat pump's share of the heat [%] *)
    LoadKW : REAL;                  (* both circuits *)
    HpKWh : LREAL;                  (* heat from the heat pump *)
    BoilerKWh : LREAL;              (* heat from the boiler and the heater *)
    PowerKWh : LREAL;               (* electricity for all the heat *)
    HotWaterKWh : LREAL;
END_STRUCT
END_TYPE
