(* Editor navigation example: no physical I/O. *)

FUNCTION_BLOCK Drive
    VAR_INPUT
        Enable : BOOL;
        Alarm : BOOL;
        TankLevel : REAL;
        MotorTemp : REAL;
    END_VAR
    VAR_OUTPUT
        Ready : BOOL;
    END_VAR

    Ready := Enable;
END_FUNCTION_BLOCK


PROGRAM NavigationDemo
    VAR
        Motor : Drive;
        Other : Drive;
        Lamp : BOOL;
        Spare : BOOL;

        WAGO_Blink1 AT %QX0.0 : BOOL := FALSE;
        WAGO_Blink2 AT %QX0.1 : BOOL := TRUE;

        WAGO_Readback1 AT %IX0.0 : BOOL;
    WAGO_Readback2 AT %IX0.1 : BOOL;

    BlinkTimer : TON;
        BlinkState : BOOL := FALSE;
    END_VAR

    (* Existing logic *)
    Motor(Enable := TRUE);
    Other(Enable := FALSE);

    Lamp := Motor.Ready;
    Spare := Other.Ready;
    Lamp := Lamp AND Motor.Ready;
    Motor.Enable := TRUE;

    (* Toggle every 2 seconds *)
    BlinkTimer(
        IN := NOT BlinkTimer.Q,
        PT := T#2s
    );

    IF BlinkTimer.Q THEN
        BlinkState := NOT BlinkState;
    END_IF;

    (* Alternate outputs *)
    WAGO_Blink1 := BlinkState;
    WAGO_Blink2 := NOT BlinkState;

END_PROGRAM
