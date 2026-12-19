(* @fields 'Pump ', 4, 3, 6, 'P1' *)
PROGRAM Main
VAR
(* @declare *)
    Name : STRING := 'P101';
    Message : STRING;
    Length : INT;
    Prefix : STRING;
    Position : INT;
    Part : STRING;
(* @end *)
END_VAR
(* @insert *)
Message := CONCAT('Pump ', Name);
Length := LEN(Message);
Prefix := LEFT(Message, 4);
Part := MID(Message, 3, 6);
Position := FIND(Message, 'P1');
(* @end *)
END_PROGRAM
