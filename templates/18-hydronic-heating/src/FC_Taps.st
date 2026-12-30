(* The model's hot water: how much of a day's use the taps take per hour, from the time of day. *)
FUNCTION FC_Taps : REAL
VAR_INPUT
    H : REAL;                       (* [h] *)
END_VAR
IF H >= 6.5 AND H < 8.5 THEN
    FC_Taps := 0.225;
ELSIF H >= 18.0 AND H < 22.0 THEN
    FC_Taps := 0.0875;
ELSIF H >= 8.5 AND H < 18.0 THEN
    FC_Taps := 0.017;
ELSE
    FC_Taps := 0.005;
END_IF;
END_FUNCTION
