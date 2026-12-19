PROGRAM Main
VAR
(* @declare *)
    DoorClosed : BOOL;
    Openings : INT;
    Opened : F_TRIG;
(* @end *)
END_VAR
(* @insert *)
Opened(CLK := DoorClosed);
IF Opened.Q THEN
    Openings := Openings + 1;
END_IF;
(* @end *)
END_PROGRAM
