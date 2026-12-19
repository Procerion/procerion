PROGRAM Main
VAR
    Demo : FB_OperationRequest;
    Enable, Request, Fault : BOOL := FALSE;
    Available : BOOL := TRUE;
    Ready, RunRequest : BOOL;
END_VAR

// Editable offline example. Connect real I/O only after configuring the target.
Demo(Enable := Enable, Request := Request, Available := Available, Fault := Fault);
Ready := Demo.Ready;
RunRequest := Demo.RunRequest;
END_PROGRAM
