(* One part of a sequence: 0 % at From0, 100 % at At100. From0 may be the higher one. *)
FUNCTION_BLOCK FB_Split
VAR_INPUT
    X : REAL;                       (* the controller's output [%] *)
    From0 : REAL := 0.0;
    At100 : REAL := 100.0;
END_VAR
VAR_OUTPUT
    Y : REAL;                       (* [%] *)
END_VAR
IF ABS(At100 - From0) < 0.001 THEN
    Y := 0.0;
ELSE
    Y := LIMIT(0.0, 100.0 * (X - From0) / (At100 - From0), 100.0);
END_IF;
END_FUNCTION_BLOCK
