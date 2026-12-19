PROGRAM Main
VAR
(* @declare *)
    Ready : BOOL := TRUE;
    Count : INT := -5;
    Total : DINT := 100000;
    Mask : WORD := 16#00FF;
    Setpoint : REAL := 21.5;
    Delay : TIME := T#2S500MS;
    Name : STRING := 'Pump 1';
(* @end *)
END_VAR
(* @insert *)
IF Ready THEN
    Total := Total + INT_TO_DINT(Count);
    Mask := Mask OR 16#0100;
    Setpoint := Setpoint + 0.5;
END_IF;
(* @end *)
END_PROGRAM
