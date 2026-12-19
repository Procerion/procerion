PROGRAM Main
VAR
    Operation : FB_OperationRequest;
    Enable, CycleStart, MachineFault : BOOL := FALSE;
    CncServiceReady : BOOL := FALSE;
    Ready, CycleStartRequested : BOOL;
END_VAR

// Connect CncServiceReady and CycleStartRequested through a future CNC service adapter.
Operation(Enable := Enable, Request := CycleStart, Available := CncServiceReady, Fault := MachineFault);
Ready := Operation.Ready;
CycleStartRequested := Operation.RunRequest;
END_PROGRAM
