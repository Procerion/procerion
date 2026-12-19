PROGRAM Main
VAR
    Demo : FB_LightingDemand;
    Enable, Occupied, ManualOn, ForceOff : BOOL := FALSE;
    LightDemand : BOOL;
END_VAR

// Editable offline example. Connect real I/O only after configuring the target.
Demo(Enable := Enable, Occupied := Occupied, ManualOn := ManualOn, ForceOff := ForceOff);
LightDemand := Demo.LightDemand;
END_PROGRAM
