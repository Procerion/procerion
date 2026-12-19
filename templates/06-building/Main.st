PROGRAM Main
VAR
    Demo : FB_ZoneDemand;
    Occupied, ScheduleActive, OverrideOff : BOOL := FALSE;
    OccupiedMode, LightingDemand, VentilationDemand : BOOL;
END_VAR

// Editable offline example. Connect real I/O only after configuring the target.
Demo(Occupied := Occupied, ScheduleActive := ScheduleActive, OverrideOff := OverrideOff);
OccupiedMode := Demo.OccupiedMode;
LightingDemand := Demo.LightingDemand;
VentilationDemand := Demo.VentilationDemand;
END_PROGRAM
