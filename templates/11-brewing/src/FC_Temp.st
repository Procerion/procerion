(* Procerion brewing template / MIT
   A temperature with one decimal and its unit for an HMI text, for example 66.5 °C. *)
FUNCTION FC_Temp : STRING[16]
VAR_INPUT
    Value : REAL;
END_VAR
VAR
    Tenths : DINT;
    Text : STRING[16];
END_VAR

Tenths := REAL_TO_DINT(Value * 10.0);
Text := '';
IF Tenths < 0 THEN
    Text := '-';
    Tenths := -Tenths;
END_IF;
Text := CONCAT(Text, DINT_TO_STRING(Tenths / 10));
Text := CONCAT(Text, '.');
Text := CONCAT(Text, DINT_TO_STRING(Tenths MOD 10));
FC_Temp := CONCAT(Text, ' °C');
END_FUNCTION
