FUNCTION_BLOCK FB_FloorRequest
VAR_INPUT
    Enable : BOOL;
    CurrentFloor : INT := 1;
    RequestedFloor : INT := 1;
END_VAR
VAR_OUTPUT
    ValidRequest, TravelNeeded : BOOL;
    TargetFloor : INT;
END_VAR

// Offline request validation only. No lift motion, doors or safety control.
ValidRequest := Enable AND (CurrentFloor >= 1) AND (CurrentFloor <= 8)
    AND (RequestedFloor >= 1) AND (RequestedFloor <= 8);
TargetFloor := CurrentFloor;
IF ValidRequest THEN
    TargetFloor := RequestedFloor;
END_IF;
TravelNeeded := ValidRequest AND (TargetFloor <> CurrentFloor);
END_FUNCTION_BLOCK
