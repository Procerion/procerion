(* Numbers from -1 to 1 that look like chance, the same ones each time. Only for the model. *)
FUNCTION_BLOCK FB_Random
VAR_INPUT
    Seed : UDINT := 1;
END_VAR
VAR_OUTPUT
    Y : REAL;
END_VAR
VAR
    State : UDINT;
END_VAR
IF State = 0 THEN
    State := Seed;
END_IF;
State := (State * 1597 + 51749) MOD 244944;
Y := UDINT_TO_REAL(State) / 122472.0 - 1.0;
END_FUNCTION_BLOCK
