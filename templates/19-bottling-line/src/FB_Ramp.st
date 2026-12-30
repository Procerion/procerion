(* Follows a value no faster than Rate per second. *)
FUNCTION_BLOCK FB_Ramp
VAR_INPUT
    Target : REAL;
    Rate : REAL := 1.0;             (* per second *)
    CycleTime : TIME := T#10ms;     (* the interval of the task *)
END_VAR
VAR_OUTPUT
    Y : REAL;
END_VAR
VAR
    Step : REAL;
END_VAR
Step := Rate * TIME_TO_REAL(CycleTime) / 1000.0;
Y := Y + LIMIT(-Step, Target - Y, Step);
END_FUNCTION_BLOCK
