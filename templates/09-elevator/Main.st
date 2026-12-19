PROGRAM Main
VAR
    Demo : FB_FloorRequest;
    Enable : BOOL := FALSE;
    CurrentFloor : INT := 1;
    RequestedFloor : INT := 2;
    ValidRequest, TravelNeeded : BOOL;
    TargetFloor : INT;
END_VAR

// Editable offline example. Connect real I/O only after configuring the target.
Demo(Enable := Enable, CurrentFloor := CurrentFloor, RequestedFloor := RequestedFloor);
ValidRequest := Demo.ValidRequest;
TravelNeeded := Demo.TravelNeeded;
TargetFloor := Demo.TargetFloor;
END_PROGRAM
