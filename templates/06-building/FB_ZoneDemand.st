FUNCTION_BLOCK FB_ZoneDemand
VAR_INPUT
    Occupied, ScheduleActive, OverrideOff : BOOL;
END_VAR
VAR_OUTPUT
    OccupiedMode, LightingDemand, VentilationDemand : BOOL;
END_VAR

OccupiedMode := Occupied AND ScheduleActive AND NOT OverrideOff;
LightingDemand := OccupiedMode;
VentilationDemand := ScheduleActive AND NOT OverrideOff;
END_FUNCTION_BLOCK
