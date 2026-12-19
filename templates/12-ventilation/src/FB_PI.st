FUNCTION_BLOCK FB_PI
(* PI controller for FBD: the signal goes from 0 to 100 %.
   Enable FALSE gives 0 % and empties the integral, so the unit starts from nothing. *)
VAR_INPUT
    Enable : BOOL;
    Setpoint : REAL;
    Actual : REAL;
    Gain : REAL := 4.0;            (* % per K *)
    IntegralTime : TIME := T#60s;
    CycleTime : TIME := T#100ms;   (* the task's cycle *)
END_VAR
VAR_OUTPUT
    Signal : REAL;                 (* 0..100 % *)
    Error : REAL;                  (* Setpoint - Actual, K *)
END_VAR
VAR
    Integral : REAL;
    Dt : REAL;
    Ti : REAL;
END_VAR
IF Enable THEN
    Error := Setpoint - Actual;
    Dt := TIME_TO_REAL(CycleTime) / 1000.0;
    Ti := TIME_TO_REAL(IntegralTime) / 1000.0;
    IF Ti > 0.0 THEN
        Integral := Integral + Gain * Error * Dt / Ti;
    END_IF;
    (* Anti-windup: the integral alone stays within 0..100 %. *)
    Integral := LIMIT(0.0, Integral, 100.0);
    Signal := LIMIT(0.0, Gain * Error + Integral, 100.0);
ELSE
    Integral := 0.0;
    Error := 0.0;
    Signal := 0.0;
END_IF;
END_FUNCTION_BLOCK
