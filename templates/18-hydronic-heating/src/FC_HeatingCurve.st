(* The heating curve: how warm the water must be for the weather, from the plant's design point.
   A radiator gives heat as its excess temperature to the power of Exponent (EN 442): 1.3 for
   radiators, 1.1 for a heated floor. *)
FUNCTION FC_HeatingCurve : REAL
VAR_INPUT
    T_Out : REAL;                   (* [°C] *)
    Room : REAL := 21.0;            (* [°C] *)
    DesignOut : REAL := -20.0;      (* the coldest day the plant is made for [°C] *)
    DesignFlow : REAL := 50.0;      (* flow and return on that day [°C] *)
    DesignReturn : REAL := 40.0;
    Exponent : REAL := 1.3;
END_VAR
VAR
    Share : REAL;                   (* of the heat on the coldest day *)
END_VAR
Share := LIMIT(0.0, (Room - T_Out) / MAX(Room - DesignOut, 1.0), 1.2);
IF Share < 0.001 THEN
    FC_HeatingCurve := Room;
ELSE
    FC_HeatingCurve := Room + EXPT(Share, 1.0 / Exponent) * ((DesignFlow + DesignReturn) / 2.0 - Room)
        + Share * (DesignFlow - DesignReturn) / 2.0;
END_IF;
END_FUNCTION
