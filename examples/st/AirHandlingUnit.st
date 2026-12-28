(* An air handling unit made in the program, to try the scope's ventilation analysis without a
   plant: views «Moist air» and «Air handling unit» of the package org.procerion.hvac.

   Run it in a task of 1 s (or 100 ms). Record the variables under «What the analysis reads» in
   the scope and choose «+ View» → «HVAC and building automation»; the analysis finds the
   channels from their names. Airflow is in m³/h and fan power in kW, as the settings start.
   From Watch: Efficiency 40 is a heat recovery that works badly, FilterDirt 2 a filter with
   twice the pressure drop, FanSpeed 60 a night setback, OutdoorMean -15 a colder day with frost
   in the heat recovery. *)
PROGRAM Main
VAR
    (* To change from Watch. *)
    OutdoorMean : REAL := -5.0;    (* degrees *)
    Efficiency : REAL := 80.0;     (* % *)
    FanSpeed : REAL := 100.0;      (* % *)
    FilterDirt : REAL := 1.0;      (* 1: clean *)
    SupplySetpoint : REAL := 20.0; (* degrees *)

    (* What the analysis reads. *)
    T_Out : REAL;
    T_Rec : REAL;
    T_Sup : REAL := 15.0;
    T_Ext : REAL := 22.0;
    T_Exh : REAL;
    RH_Out : REAL := 85.0;
    RH_Ext : REAL := 20.0;    (* dry winter air: nothing condenses *)
    V_Sup : REAL;
    V_Ext : REAL;
    P_Sup : REAL;
    P_Ext : REAL;
    dP_Out : REAL;
    dP_Ext : REAL;

    Clock : REAL;                  (* seconds, over again every hour *)
    Speed : REAL := 1.0;
    Goal : REAL;
END_VAR

Clock := TIME_TO_REAL(TIME()) / 1000.0;
T_Out := OutdoorMean + 2.0 * SIN(Clock / 300.0);
T_Ext := 22.0 + 0.3 * SIN(Clock / 170.0);
RH_Ext := 20.0 + 2.0 * SIN(Clock / 230.0);

(* The fans go slowly to their speed. *)
Speed := Speed + (LIMIT(0.2, FanSpeed / 100.0, 1.0) - Speed) * 0.05;
V_Sup := 10800.0 * Speed;
V_Ext := 11200.0 * Speed;
P_Sup := 2.4 * Speed * Speed * Speed;
P_Ext := 2.1 * Speed * Speed * Speed;
dP_Out := 80.0 * FilterDirt * Speed * Speed;
dP_Ext := 65.0 * FilterDirt * Speed * Speed;

(* The heat recovery, and the heating coil after it when there is something left to heat. *)
T_Rec := T_Out + Efficiency / 100.0 * (T_Ext - T_Out);
T_Exh := T_Ext - Efficiency / 100.0 * V_Sup / V_Ext * (T_Ext - T_Out);
Goal := MAX(T_Rec, SupplySetpoint);
T_Sup := T_Sup + (Goal - T_Sup) * 0.05;
END_PROGRAM
