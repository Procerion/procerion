(* Procerion brewing template / MIT
   A time as hh:mm:ss for an HMI, for example 00:42:18. Negative times are 00:00:00. *)
FUNCTION FC_Clock : STRING[12]
VAR_INPUT
    Value : TIME;
END_VAR
VAR
    Total : DINT;
    Hours : DINT;
    Minutes : DINT;
    Seconds : DINT;
    Text : STRING[12];
END_VAR

Total := TIME_TO_DINT(Value) / 1000;
IF Total < 0 THEN
    Total := 0;
END_IF;
Hours := Total / 3600;
Minutes := (Total / 60) MOD 60;
Seconds := Total MOD 60;
Text := '';
IF Hours < 10 THEN
    Text := '0';
END_IF;
Text := CONCAT(Text, DINT_TO_STRING(Hours));
Text := CONCAT(Text, ':');
IF Minutes < 10 THEN
    Text := CONCAT(Text, '0');
END_IF;
Text := CONCAT(Text, DINT_TO_STRING(Minutes));
Text := CONCAT(Text, ':');
IF Seconds < 10 THEN
    Text := CONCAT(Text, '0');
END_IF;
Text := CONCAT(Text, DINT_TO_STRING(Seconds));
FC_Clock := Text;
END_FUNCTION
