(* What the sensors of the air handling unit measure. *)
TYPE ST_Air :
STRUCT
    T_Out : REAL := -8.0;           (* outdoor air [°C] *)
    T_Rec : REAL := 15.0;           (* after the heat recovery *)
    T_Sup : REAL := 19.0;           (* supply air *)
    T_Ext : REAL := 21.0;           (* extract air *)
    T_Exh : REAL := 5.0;            (* exhaust air *)
    RH_Out : REAL := 85.0;          (* relative humidity [%] *)
    RH_Rec : REAL := 30.0;
    RH_Sup : REAL := 30.0;
    RH_Ext : REAL := 30.0;
    V_Sup : REAL;                   (* airflow [m³/h] *)
    V_Ext : REAL;
    P_Sup : REAL;                   (* fan power [kW] *)
    P_Ext : REAL;
    dP_Out : REAL;                  (* pressure drop of the filters [Pa] *)
    dP_Ext : REAL;
    P_Duct : REAL;                  (* pressure in the supply duct [Pa] *)
    T_Water : REAL := 30.0;         (* water leaving the heating coil [°C] *)
    HeatKW : REAL;                  (* the heating coil *)
    CoolKW : REAL;                  (* the cooling coil *)
END_STRUCT
END_TYPE
