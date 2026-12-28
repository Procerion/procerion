(* A temperature loop made in the program, to try the scope's control analysis without a
   plant: views «PID analysis» and «Loop quality» of the package org.procerion.control.

   Run it in a task of 100 ms. Record Setpoint, Measured, Output, PPart, IPart, Kp and Ti in
   the scope, choose «+ View» → «Process control»; the analysis finds the channels from their
   names. The setpoint steps between 18 and 22 degrees every StepEvery.
   The first tuning is slow (settled after some 85 s). Press «Keep as before», set Kp to 8 and Ti to
   T#12s from Watch, and see the next steps beside it (some 14 s). Kp 30 with Ti T#8s swings for a
   minute before it settles. *)
PROGRAM Main
VAR
    TaskCycle : REAL := 0.1;       (* the task's interval in seconds *)
    StepEvery : TIME := T#120s;
    AutoStep : BOOL := TRUE;

    Setpoint : REAL := 18.0;       (* degrees *)
    Measured : REAL := 18.0;
    Output : REAL;                 (* 0..100 % *)

    Kp : REAL := 4.0;              (* % per degree *)
    Ti : TIME := T#20s;
    PPart : REAL;
    IPart : REAL := 30.0;

    (* The plant: 0.2 degrees per % over 12 degrees, two time constants and a dead time. *)
    Outside : REAL := 12.0;
    Air : REAL := 18.0;
    Delay : ARRAY[0..14] OF REAL := [15(30.0)];
    Index : INT;

    StepTimer : TON;
    Error : REAL;
END_VAR

StepTimer(IN := AutoStep AND NOT StepTimer.Q, PT := StepEvery);
IF StepTimer.Q THEN
    IF Setpoint > 20.0 THEN
        Setpoint := 18.0;
    ELSE
        Setpoint := 22.0;
    END_IF;
END_IF;

(* PI with its integral stopped at the limits. *)
Error := Setpoint - Measured;
PPart := Kp * Error;
IF Ti > T#0s THEN
    IPart := LIMIT(0.0, IPart + Kp * Error * TaskCycle * 1000.0 / TIME_TO_REAL(Ti), 100.0);
END_IF;
Output := LIMIT(0.0, PPart + IPart, 100.0);

(* 1.5 s of dead time, then the air (12 s) and the sensor (2 s). *)
Air := Air + (Outside + 0.2 * Delay[Index] - Air) * TaskCycle / 12.0;
Delay[Index] := Output;
Index := (Index + 1) MOD 15;
Measured := Measured + (Air - Measured) * TaskCycle / 2.0;
END_PROGRAM
