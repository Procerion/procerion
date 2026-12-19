PROGRAM Main
VAR
    StartButton AT %IX0.0 : BOOL;
    StopButton AT %IX0.1 : BOOL;
    Motor AT %QX0.0 : BOOL;
END_VAR
(* Start/stop with self-holding: Stop wins. *)
Motor := (StartButton OR Motor) AND NOT StopButton;
END_PROGRAM
