(* People at a crossing: they come, press the button and wait for green. Only for the model. *)
FUNCTION_BLOCK FB_WalkModel
VAR_INPUT
    Go : BOOL;                      (* green, not flashing *)
    PerHour : REAL;                 (* people *)
    Chance : REAL;                  (* 0 to 1, new for each call *)
END_VAR
VAR_OUTPUT
    Waiting : INT;
    Button : BOOL;
    Crossing : BOOL;                (* someone is on the road *)
    People : UDINT;
    WaitSum : LREAL;                (* [s] *)
END_VAR
VAR
    Left : REAL;                    (* until the last one is across [s] *)
    Before : INT;
    Pressed : REAL;                 (* [s] *)
END_VAR
IF Chance < PerHour * 0.1 / 3600.0 THEN
    Waiting := Waiting + 1;
END_IF;
WaitSum := WaitSum + INT_TO_REAL(Waiting) * 0.1;
IF Waiting > Before THEN
    Pressed := 0.5;
END_IF;
IF Go AND Waiting > 0 THEN
    People := People + INT_TO_UDINT(Waiting);
    Waiting := 0;
    Left := 8.0;
END_IF;
Before := Waiting;
Pressed := MAX(0.0, Pressed - 0.1);
Button := Pressed > 0.0;
Left := MAX(0.0, Left - 0.1);
Crossing := Left > 0.0;
END_FUNCTION_BLOCK
