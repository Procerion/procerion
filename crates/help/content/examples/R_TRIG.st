PROGRAM Main
VAR
(* @declare *)
    Button : BOOL;
    Presses : INT;
    Pressed : R_TRIG;
(* @end *)
END_VAR
(* @insert *)
Pressed(CLK := Button);
IF Pressed.Q THEN
    Presses := Presses + 1;
END_IF;
(* @end *)
END_PROGRAM
