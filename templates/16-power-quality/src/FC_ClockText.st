(* Seconds since 1970 as hh:mm:ss. *)
FUNCTION FC_ClockText : STRING[8]
VAR_INPUT
    Seconds : LINT;
END_VAR
VAR
    Day : DINT;
    Two : STRING[3];
    Text : STRING[12];
END_VAR
Day := LINT_TO_DINT(Seconds MOD 86400);
Two := DINT_TO_STRING(100 + Day / 3600);
Text := RIGHT(Two, 2);
Two := DINT_TO_STRING(100 + (Day / 60) MOD 60);
Text := CONCAT(Text, ':', RIGHT(Two, 2));
Two := DINT_TO_STRING(100 + Day MOD 60);
FC_ClockText := CONCAT(Text, ':', RIGHT(Two, 2));
END_FUNCTION
