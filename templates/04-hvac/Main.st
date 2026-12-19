PROGRAM Main
VAR
    Demo : FB_HeatingDemand;
    Enable : BOOL := FALSE;
    Temperature : REAL := 20.0;
    Setpoint : REAL := 21.0;
    Deadband : REAL := 1.0;
    HeatDemand : BOOL;
END_VAR

// Editable offline example. Connect real I/O only after configuring the target.
Demo(Enable := Enable, Temperature := Temperature, Setpoint := Setpoint, Deadband := Deadband);
HeatDemand := Demo.Demand;
END_PROGRAM
