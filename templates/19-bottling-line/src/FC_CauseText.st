(* Why the line stands still. *)
FUNCTION FC_CauseText : STRING[30]
VAR_INPUT
    Cause : INT;
END_VAR
CASE Cause OF
    0: FC_CauseText := 'Runs';
    1: FC_CauseText := 'Waits for empty bottles';
    2: FC_CauseText := 'The packer holds the line';
    3: FC_CauseText := 'Waits for juice';
    4: FC_CauseText := 'Caps';
    5: FC_CauseText := 'A guard is open';
    6: FC_CauseText := 'A bad bottle was not rejected';
    7: FC_CauseText := 'Emergency stop';
    8: FC_CauseText := 'Change of bottle';
    9: FC_CauseText := 'Too little compressed air';
ELSE
    FC_CauseText := 'Planned stop';
END_CASE;
END_FUNCTION
