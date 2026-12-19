(* Watchdog test for the Procerion runtime. Choose Mode, build and deploy:
   0 = normal: counts scans.
   1 = hang: the first scan never ends. The watchdog moves the scan thread to normal priority
       and the state becomes ERROR; the device stays reachable. Restart the runtime.
   2 = overload: every scan takes about 3 ms in a 1 ms cycle (set MainTask to 1 ms). The
       watchdog stops the program after 100 ms, turns the outputs off, and the state becomes
       ERROR.
   After a restart of the runtime the program is not started automatically; deploy it again
   with Mode 0, or press Start. *)
PROGRAM Main
VAR
    Mode : INT := 0;
    Scans : DINT := 0;
    Lamp AT %QX0.0 : BOOL;
    Spin : BOOL := TRUE;
    i : DINT;
    x : REAL := 0.0;
END_VAR

Scans := Scans + 1;
Lamp := TRUE;
IF Mode = 1 THEN
    WHILE Spin DO
        x := x + 1.0;
    END_WHILE;
ELSIF Mode = 2 THEN
    FOR i := 1 TO 3000 DO
        x := SIN(x + 1.0);
    END_FOR;
END_IF;
END_PROGRAM
