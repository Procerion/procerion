TYPE
    E_Mode : (Off, Manual, Automatic);
    ST_Pump : STRUCT
        Mode : E_Mode;
        Running : BOOL;
        Speed : REAL;
    END_STRUCT;
END_TYPE

PROGRAM Main
VAR
    Pump : ST_Pump;
END_VAR
(* @insert *)
CASE Pump.Mode OF
    Off:
        Pump.Running := FALSE;
    Manual, Automatic:
        Pump.Running := Pump.Speed > 0.0;
END_CASE;
(* @end *)
END_PROGRAM
