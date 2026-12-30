(* The outdoor temperature: a replacement when the sensor is broken, and a slow mean as the walls feel it. *)
FUNCTION_BLOCK FB_OutdoorSensor
VAR_INPUT
    Raw : REAL;                     (* the sensor [°C] *)
    Seconds : REAL;                 (* time gone since the last call *)
    Restart : BOOL;                 (* the mean begins at the sensor's value *)
    Replacement : REAL := -5.0;     (* when the sensor never worked [°C] *)
    MeanHours : REAL := 24.0;       (* time constant of the mean *)
END_VAR
VAR_OUTPUT
    T : REAL;                       (* [°C] *)
    Mean : REAL;                    (* [°C] *)
    Failed : BOOL;
END_VAR
VAR
    Known : BOOL;
    Slow : LREAL;
END_VAR
Failed := Raw < -45.0 OR Raw > 45.0;
IF Failed THEN
    (* The last mean is nearer the truth than any fixed number. *)
    IF Known THEN
        T := LREAL_TO_REAL(Slow);
    ELSE
        T := Replacement;
    END_IF;
ELSE
    T := Raw;
    IF Restart OR NOT Known THEN
        Slow := REAL_TO_LREAL(Raw);
        Known := TRUE;
    END_IF;
    Slow := Slow + (REAL_TO_LREAL(Raw) - Slow) * REAL_TO_LREAL(MIN(Seconds / 3600.0 / MAX(MeanHours, 0.01), 1.0));
END_IF;
IF Known THEN
    Mean := LREAL_TO_REAL(Slow);
ELSE
    Mean := Replacement;
END_IF;
END_FUNCTION_BLOCK
