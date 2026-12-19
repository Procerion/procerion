(* Watchdog test with K-bus outputs for the Procerion runtime on the PFC200 lab node
   (io kind "kbus"). All 38 digital outputs (%QB96..%QB100, see KbusTest.st) go on; after
   DelayMs the chosen Mode starts. Choose Mode, build and deploy:
   0 = normal: the outputs stay on. Stop turns them off.
   1 = hang: the scan never ends. The scan thread cannot write the outputs any more; the
       runtime's watchdog thread turns them off (runtime v0.3.6; the DAL watchdog does not).
       Expected: the outputs go off about 100 ms after the hang, the state becomes
       ERROR and the device stays reachable. Restart the runtime afterwards.
   2 = overload: Load iterations of SIN make every scan longer than the cycle (30000 take
       about 17 ms on a 750-8212, plus the 4 ms bus cycle; raise Load if no overrun). The runtime
       stops the program after 100 ms and turns the outputs off itself; the state becomes ERROR.
   Do not use WatchdogTest.st on this node: its %QX0.0 is a control byte of a special module.
   Set CycleMs to the MainTask interval (Task configuration). *)
PROGRAM Main
VAR
    Mode : INT := 1;
    DelayMs : DINT := 3000;
    Load : DINT := 30000;
    CycleMs : DINT := 10;
    Elapsed : DINT := 0;
    Scans : DINT := 0;

    Out96 AT %QB96 : BYTE;
    Out97 AT %QB97 : BYTE;
    Out98 AT %QB98 : BYTE;
    Out99 AT %QB99 : BYTE;
    Out100 AT %QB100 : BYTE;

    Spin : BOOL := TRUE;
    i : DINT;
    x : REAL := 0.0;
END_VAR

Scans := Scans + 1;
Out96 := 16#FF;
Out97 := 16#FF;
Out98 := 16#FF;
Out99 := 16#FF;
Out100 := 16#3F;

IF Elapsed < DelayMs THEN
    Elapsed := Elapsed + CycleMs;
ELSIF Mode = 1 THEN
    WHILE Spin DO
        x := x + 1.0;
    END_WHILE;
ELSIF Mode = 2 THEN
    FOR i := 1 TO Load DO
        x := SIN(x + 1.0);
    END_FOR;
END_IF;
END_PROGRAM
