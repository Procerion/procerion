FUNCTION_BLOCK FB_OperationRequest
VAR_INPUT
    Enable, Request, Available, Fault : BOOL;
END_VAR
VAR_OUTPUT
    Ready, RunRequest : BOOL;
END_VAR

// Request/status logic only; no axis, spindle or machine safety control.
Ready := Enable AND Available AND NOT Fault;
RunRequest := Ready AND Request;
END_FUNCTION_BLOCK
