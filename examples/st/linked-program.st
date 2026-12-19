TYPE TState : STRUCT Enabled : BOOL; END_STRUCT END_TYPE
VAR_GLOBAL Shared : BOOL := TRUE; END_VAR
FUNCTION InvertValue : BOOL
VAR_INPUT Value : BOOL; END_VAR
InvertValue := NOT Value;
END_FUNCTION
FUNCTION_BLOCK LocalCounter
VAR_OUTPUT Count : INT; END_VAR
IF Count < 100 THEN Count := Count + 1; ELSE Count := 0; END_IF;
END_FUNCTION_BLOCK
PROGRAM Linked
VAR Data : TState; Counter : LocalCounter; Result : BOOL; END_VAR
Counter();
Data.Enabled := Shared;
Result := InvertValue(Value := Data.Enabled);
END_PROGRAM
