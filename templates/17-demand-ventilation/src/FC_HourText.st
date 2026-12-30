(* The time of day as hh:mm. *)
FUNCTION FC_HourText : STRING[8]
VAR_INPUT
    HourOfDay : REAL;               (* [h] *)
END_VAR
VAR
    Minutes : DINT;
    HH : STRING[4];
    MM : STRING[4];
END_VAR
Minutes := REAL_TO_DINT(HourOfDay * 60.0 - 0.5) MOD 1440;
HH := DINT_TO_STRING(100 + Minutes / 60);
MM := DINT_TO_STRING(100 + Minutes MOD 60);
FC_HourText := CONCAT(RIGHT(HH, 2), ':', RIGHT(MM, 2));
END_FUNCTION
