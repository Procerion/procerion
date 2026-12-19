(* Procerion brewing template / MIT
   PI temperature control of a heater. Power is 0..100 %; Heater is the same power as a
   time-proportioned on/off output over Period, for a contactor or an SSR.
   Enable FALSE: power 0 and the integral starts again. *)
FUNCTION_BLOCK FB_TempControl
VAR_INPUT
    Enable : BOOL;
    Temperature : REAL;
    Setpoint : REAL;
    (* Power per degree below the setpoint, in %. *)
    Gain : REAL := 25.0;
    (* The integral's time; 0 turns it off. *)
    IntegralTime : TIME := T#10m;
    (* Upper limit of the power, in %. *)
    MaxPower : REAL := 100.0;
    Period : TIME := T#10s;
    CycleTime : TIME := T#100ms;
    (* Simulation: time runs this many times faster. *)
    Speed : REAL := 1.0;
END_VAR
VAR_OUTPUT
    Power : REAL;
    Heater : BOOL;
END_VAR
VAR
    Integral : REAL;
    PeriodElapsed : REAL;
    Error : REAL;
    Seconds : REAL;
    Unlimited : REAL;
END_VAR

Seconds := TIME_TO_REAL(CycleTime) / 1000.0 * Speed;
IF NOT Enable THEN
    Integral := 0.0;
    Power := 0.0;
    Heater := FALSE;
    PeriodElapsed := 0.0;
    RETURN;
END_IF;

Error := Setpoint - Temperature;
Unlimited := Gain * Error + Integral;
(* The integral only grows while the output is not at a limit (anti windup). *)
IF IntegralTime > T#0s THEN
    IF (Unlimited < MaxPower OR Error < 0.0) AND (Unlimited > 0.0 OR Error > 0.0) THEN
        Integral := Integral + Gain * Error * Seconds / (TIME_TO_REAL(IntegralTime) / 1000.0);
    END_IF;
END_IF;
Power := LIMIT(0.0, Gain * Error + Integral, MaxPower);

(* Time-proportioned output: on for Power % of each period. *)
PeriodElapsed := PeriodElapsed + Seconds;
IF PeriodElapsed >= TIME_TO_REAL(Period) / 1000.0 THEN
    PeriodElapsed := 0.0;
END_IF;
Heater := PeriodElapsed < TIME_TO_REAL(Period) / 1000.0 * Power / 100.0;
END_FUNCTION_BLOCK
