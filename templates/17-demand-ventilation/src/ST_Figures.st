(* Key figures and energy, worked out by the supervision. *)
TYPE ST_Figures :
STRUCT
    RecoveredKW : REAL;             (* from the wheel to the supply air *)
    Efficiency : REAL;              (* of the heat recovery, after the supply air [%] *)
    SFP : REAL;                     (* both fans [kW/(m³/s)] *)
    FanKW : REAL;                   (* both fans *)
    FilterShare : REAL := 1.0;      (* the filter's drop over that of a clean one *)
    HighestCO2 : REAL := 450.0;     (* of the zones [ppm] *)
    RecoveredKWh : LREAL;
    HeatKWh : LREAL;
    CoolKWh : LREAL;
    FanKWh : LREAL;
END_STRUCT
END_TYPE
