(* Model: the rooms of a circuit. The walls hold the heat for a day and more. *)
FUNCTION_BLOCK FB_RoomModel
VAR_INPUT
    Seconds : REAL;                 (* time gone since the last call *)
    HeatKW : REAL;
    T_Out : REAL;                   (* [°C] *)
    Loss : REAL := 0.65;            (* [kW/K] *)
    GainKW : REAL := 3.0;           (* people, lamps and machines *)
    Hours : REAL := 30.0;           (* time constant *)
END_VAR
VAR_OUTPUT
    T : REAL := 21.0;               (* [°C] *)
END_VAR
VAR
    Temp : LREAL := 21.0;
END_VAR
Temp := Temp + (REAL_TO_LREAL((HeatKW + GainKW) / Loss + T_Out) - Temp) * REAL_TO_LREAL(Seconds / 3600.0 / Hours);
T := LREAL_TO_REAL(Temp);
END_FUNCTION_BLOCK
