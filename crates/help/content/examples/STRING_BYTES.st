PROGRAM Main
VAR
(* @declare *)
    Message : STRING := 'Hello';
    Frame : ARRAY [0..15] OF BYTE;
    FirstByte : INT;
    Reply : STRING;
    ReplyLength : INT;
(* @end *)
END_VAR
(* @insert *)
Frame := STRING_TO_ARRAY_OF_BYTE(Message);
FirstByte := BYTE_TO_INT(Frame[0]);
Reply := ARRAY_OF_BYTE_TO_STRING(Frame);
ReplyLength := LEN(Reply);
(* @end *)
END_PROGRAM
