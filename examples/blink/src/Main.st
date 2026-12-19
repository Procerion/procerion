PROGRAM Main
VAR
    Lamp : BOOL := FALSE;
    Counter : INT := 0;
    Message : STRING := 'Procerion';
END_VAR
(* Editor demo. No ST execution or physical I/O is connected. *)
IF Counter < 10 THEN
    Counter := Counter + 1;
    Lamp := NOT Lamp;
ELSE
    Counter := 0;
END_IF;

// Type La or Cou below to see local variable hints.
END_PROGRAM

