(* A PI controller with limits. The integral stops at a limit, and starts from StartValue. *)
FUNCTION_BLOCK FB_PI
VAR_INPUT
    Enable : BOOL;                  (* FALSE: the output is StartValue *)
    SP : REAL;                      (* setpoint *)
    PV : REAL;                      (* measurement *)
    Kp : REAL := 1.0;               (* output per unit of error *)
    Ti : TIME := T#30s;             (* integral time; T#0s: P only *)
    LowLimit : REAL := 0.0;
    HighLimit : REAL := 100.0;
    StartValue : REAL := 0.0;
    CycleTime : TIME := T#10ms;     (* the interval of the task *)
END_VAR
VAR_OUTPUT
    Y : REAL;
    AtLimit : BOOL;
END_VAR
VAR
    Error : REAL;
    Integral : REAL;
    Wanted : REAL;
END_VAR
IF NOT Enable THEN
    Integral := LIMIT(LowLimit, StartValue, HighLimit);
    Y := Integral;
    AtLimit := FALSE;
    RETURN;
END_IF;
Error := SP - PV;
IF Ti > T#0s THEN
    Integral := Integral + Kp * Error * TIME_TO_REAL(CycleTime) / TIME_TO_REAL(Ti);
END_IF;
Wanted := Kp * Error + Integral;
Y := LIMIT(LowLimit, Wanted, HighLimit);
AtLimit := Y <> Wanted;
IF AtLimit THEN
    (* No more than what holds the output at its limit. *)
    Integral := LIMIT(LowLimit, Integral, HighLimit);
    IF Wanted > HighLimit AND Error > 0.0 THEN
        Integral := MIN(Integral, MAX(LowLimit, HighLimit - Kp * Error));
    ELSIF Wanted < LowLimit AND Error < 0.0 THEN
        Integral := MAX(Integral, MIN(HighLimit, LowLimit - Kp * Error));
    END_IF;
END_IF;
END_FUNCTION_BLOCK
