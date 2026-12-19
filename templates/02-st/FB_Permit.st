FUNCTION_BLOCK FB_Permit
VAR_INPUT
    Enable : BOOL;
    Interlock : BOOL;
END_VAR
VAR_OUTPUT
    Allowed : BOOL;
END_VAR
Allowed := Enable AND Interlock;
END_FUNCTION_BLOCK
