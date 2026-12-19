FUNCTION_BLOCK FB_LightingDemand
VAR_INPUT
    Enable, Occupied, ManualOn, ForceOff : BOOL;
END_VAR
VAR_OUTPUT
    LightDemand : BOOL;
END_VAR

// ForceOff has priority over occupancy and ManualOn.
LightDemand := Enable AND NOT ForceOff AND (Occupied OR ManualOn);
END_FUNCTION_BLOCK
