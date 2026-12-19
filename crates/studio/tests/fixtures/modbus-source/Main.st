(* Test fixture: eleven read-only DINT inputs from a loopback Modbus source. *)
PROGRAM Main
VAR
    Link : FB_LINK_WATCH;
    Input0 AT %ID100 : DINT;
    Input1 AT %ID101 : DINT;
    Input2 AT %ID102 : DINT;
    Input3 AT %ID103 : DINT;
    Input4 AT %ID104 : DINT;
    Input5 AT %ID105 : DINT;
    Input6 AT %ID106 : DINT;
    Input7 AT %ID107 : DINT;
    Input8 AT %ID108 : DINT;
    Input9 AT %ID109 : DINT;
    Input10 AT %ID110 : DINT;
    LinkAlive : BOOL;
END_VAR
Link(Heartbeat := Input1, CycleTimeS := 0.1, TimeoutS := 1.0);
LinkAlive := Link.Alive;
END_PROGRAM
